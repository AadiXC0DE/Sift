import { useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import shimSource from './mail-shim.js?raw';
import { useSettings } from '../../stores/settingsStore';
import { api } from '../../app/ipc/commands';
import {
  createFrameFinder,
  escapeFinder,
  focusFinder,
  registerFinder,
  resolveFindResult,
  subscribeFindRequests,
  type FrameFinder,
} from './find';
import { bodyNames, lightOnly } from './mailColors';
import mailCss from '../../styles/mail-frame.css?raw';

interface Props {
  messageId: string;
  html?: string;
  allowed: boolean;
  /**
   * The renderer's own verdict on the message's palette: true when the message
   * only paints white/transparent backgrounds. A dark app theme is only applied
   * on top of such a message — a newsletter with a baked-in dark palette stays
   * on a light surface, because "dark text on a dark background" is worse than
   * a bright frame (P9.2).
   */
  darkSafe: boolean;
}

/** Longest URL we forward to the native opener (P9.2). */
const MAX_URL_LENGTH = 2048;
/** Message heights are clamped to a finite, sane band before they size the frame. */
const MIN_FRAME_HEIGHT = 1;
const MAX_FRAME_HEIGHT = 100_000;

/**
 * Keys the frame may forward as list/reader navigation (P9.2). The shim already
 * restricts what it posts; this is the second, authoritative check, so a
 * crafted payload cannot reach the keymap engine and run an application
 * command from inside mail HTML.
 */
const FORWARDED_KEYS = new Set(['j', 'k', 'e', '#', 's', 'h', 'l', 'r', 'n', 'p', 'o', '/']);

function randomToken(): string {
  const bytes = new Uint8Array(16);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

/**
 * Something of the app's look, tracked from the root element the settings store
 * writes to. `system` resolves to a concrete `data-theme`, so the attributes
 * are the authority and no media query is needed here.
 */
function useAppLook<T extends string | boolean>(read: () => T): T {
  return useSyncExternalStore((notify) => {
    const observer = new MutationObserver(notify);
    const attributeFilter = ['data-theme', 'data-colors'];
    observer.observe(document.documentElement, { attributes: true, attributeFilter });
    return () => observer.disconnect();
  }, read);
}

const isDark = () => document.documentElement.dataset.theme === 'dark';

/** The colours of the user's theme for a message without colours of its own. */
function themeColors(): string {
  const { dataset, style } = document.documentElement;
  if (!dataset.colors) return '';
  const color = (name: string) => style.getPropertyValue(name);
  return `:where(body.sift-mail){color:${color('--n9')};background:${color('--n0')};--sift-mark:${color('--accent-soft')};--sift-quote:${color('--n7')};--sift-quote-summary:${color('--n6')}}:where(body.sift-mail a){color:${color('--accent-text')}}`;
}

// Pooled iframes (2) are managed by the parent; this component is the frame itself.
export function MailFrame({ messageId, html, allowed, darkSafe }: Props) {
  const ref = useRef<HTMLIFrameElement>(null);
  const [height, setHeight] = useState<number | null>(null);
  const [hoverHref, setHoverHref] = useState<string | null>(null);
  // Both the CSP nonce and the frame token come from the platform CSPRNG and
  // live for exactly one frame (P9.2); a token is what ties a message event to
  // *this* frame, since the source check alone cannot distinguish two frames
  // that share an origin.
  const nonce = useMemo(randomToken, []);
  const token = useMemo(randomToken, []);
  const appDark = useAppLook(isDark);
  const colors = useAppLook(themeColors);
  // A white table or explicitly dark text is still authored presentation.
  // Keep rich mail on its own light canvas rather than recoloring only its
  // inherited text. Plain unstyled messages can safely follow the app theme.
  const authoredPalette = /<style\b|\b(?:bgcolor|color)\s*=|\bstyle\s*=/i.test(html ?? '');
  const mode = useSettings((s) => s.settings.darkModeEmails);
  const plain = darkSafe && !authoredPalette;
  // `always` darkens designed mail too, by inverting the page and then putting
  // its pictures back; `never` keeps every message on white.
  const surface =
    !appDark || mode === 'never' ? 'light' : plain ? 'dark' : mode === 'always' ? 'inverted' : 'light';
  const ownColors = plain && (surface === 'dark') === appDark ? colors : '';
  const size = useSettings((s) => s.settings.messageFontSize);
  const finderRef = useRef<FrameFinder | null>(null);

  const srcdoc = useMemo(() => {
    const remote = allowed ? ' http: https:' : '';
    // `sift-att:` is the app's own scheme for cached inline content: it is
    // local, never touches the network, and lets a cached body keep its CID
    // references instead of carrying base64 bytes through every IPC payload.
    const csp = `default-src 'none'; img-src data: blob: sift-att:${remote}; media-src data: blob: sift-att:${remote}; style-src 'unsafe-inline'${remote}; font-src data:${remote}; script-src 'nonce-${nonce}'; frame-src 'none'; object-src 'none'; form-action 'none'; base-uri 'none'`;
    const own = bodyNames(html ?? '');
    const id = own.id ? ` id="${own.id}"` : '';
    // Keep script bytes identical to mail-shim.js: the packaged app CSP allows
    // that exact hash. Put per-frame secrets in attributes, never in the source.
    return `<!doctype html><html><head><meta http-equiv="Content-Security-Policy" content="${csp}"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="referrer" content="no-referrer"><style>${mailCss}:where(body.sift-mail){font-size:${Number(size) || 14}px}${ownColors}</style></head><body class="sift-mail sift-mail-${surface}${own.classes && ` ${own.classes}`}"${id}>${lightOnly(html ?? '')}<script nonce="${nonce}" data-token="${token}">${shimSource}</script></body></html>`;
  }, [allowed, html, nonce, token, surface, ownColors, size]);

  useEffect(() => {
    const finder = createFrameFinder(messageId);
    finderRef.current = finder;
    const unregister = registerFinder(finder);
    // Requests for this frame are posted in, token and all (P9.3): the app
    // document cannot call into a sandboxed frame, and the token is what ties
    // the answer back to this message rather than to its neighbour.
    const unsubscribe = subscribeFindRequests((req) => {
      if (req.messageId !== messageId) return;
      const target = ref.current?.contentWindow;
      // No frame yet: find() gives up on its own timeout instead of hanging.
      if (!target) return;
      target.postMessage(
        {
          __siftFindReq: true,
          token,
          type: 'find',
          q: req.q,
          direction: req.direction,
          reset: req.reset,
        },
        '*',
      );
    });
    return () => {
      unsubscribe();
      unregister();
      finderRef.current = null;
    };
  }, [messageId, token]);

  // A new body reloads the frame, so whatever the previous one highlighted is
  // gone while the find bar still shows a count: drop the stale search (P9.3).
  useEffect(() => {
    finderRef.current?.clear();
  }, [srcdoc]);

  useEffect(() => {
    setHeight(null);
    const h = (e: MessageEvent) => {
      const frame = ref.current?.contentWindow;
      // Exact source first: another window's message must be ignored outright.
      if (!frame || e.source !== frame) return;
      const data = e.data as
        | {
            __sift?: unknown;
            token?: unknown;
            type?: unknown;
            height?: unknown;
            href?: unknown;
            text?: unknown;
            key?: unknown;
            metaKey?: unknown;
            ctrlKey?: unknown;
            altKey?: unknown;
            count?: unknown;
            index?: unknown;
          }
        | null
        | undefined;
      if (!data || typeof data !== 'object' || data.__sift !== true) return;
      if (data.token !== token) return;
      switch (data.type) {
        case 'size': {
          const reported = Number(data.height);
          if (!Number.isFinite(reported)) return;
          setHeight(Math.min(MAX_FRAME_HEIGHT, Math.max(MIN_FRAME_HEIGHT, Math.ceil(reported))));
          return;
        }
        case 'link': {
          const href = typeof data.href === 'string' ? data.href : '';
          if (!href || href.length > MAX_URL_LENGTH) return;
          if (href.startsWith('javascript:')) return;
          if (href.startsWith('http://') || href.startsWith('https://') || href.startsWith('mailto:')) {
            // phishing heuristic: visible text looks like URL with different host
            const text = typeof data.text === 'string' ? data.text : '';
            try {
              const looksUrl = /https?:\/\//.test(text);
              if (looksUrl) {
                const h1 = new URL(href).host;
                const m = text.match(/https?:\/\/([^/\s)]+)/);
                if (m && m[1] !== h1) {
                  if (
                    !window.confirm(`This link shows “${text.slice(0, 60)}” but goes to ${h1}. Open anyway?`)
                  )
                    return;
                }
              }
            } catch {
              /* ignore */
            }
            void api.app_open_url(href);
          }
          return;
        }
        case 'hover': {
          const href = typeof data.href === 'string' && data.href.length <= MAX_URL_LENGTH ? data.href : null;
          setHoverHref(href);
          return;
        }
        case 'key': {
          // A forwarded key is navigation only: no modifiers, verified
          // whitelist. Anything else is dropped, not re-dispatched.
          if (typeof data.key !== 'string' || !FORWARDED_KEYS.has(data.key)) return;
          if (data.metaKey || data.ctrlKey || data.altKey) return;
          window.dispatchEvent(new KeyboardEvent('keydown', { key: data.key, bubbles: true }));
          return;
        }
        case 'find-result': {
          const count = Number(data.count);
          const index = Number(data.index);
          // A frame that cannot count its own matches answers nothing useful.
          if (!Number.isFinite(count) || !Number.isFinite(index)) return;
          resolveFindResult(messageId, { count, index });
          return;
        }
        case 'find-open': {
          // Cmd/Ctrl+F pressed inside the message (P9.3). The frame cannot open
          // the app's find bar, so it hands the intent over: this frame becomes
          // the target, and the app's own keymap path runs exactly as if the
          // key had been pressed over the reader.
          focusFinder(messageId);
          window.dispatchEvent(new KeyboardEvent('keydown', { key: 'f', metaKey: true, bubbles: true }));
          return;
        }
        case 'find-escape': {
          // Escape inside the message travels the app's Escape path, so the
          // overlay stack closes whichever surface is on top.
          escapeFinder();
          return;
        }
        default:
          return;
      }
    };
    window.addEventListener('message', h);
    return () => window.removeEventListener('message', h);
  }, [messageId, srcdoc, token]);

  // Safety net: never leave the link preview stuck over the message.
  useEffect(() => {
    if (!hoverHref) return;
    const t = setTimeout(() => setHoverHref(null), 4000);
    return () => clearTimeout(t);
  }, [hoverHref]);

  return (
    <div style={{ position: 'relative' }}>
      <iframe
        ref={ref}
        title="Email"
        // Scripts are needed for the size shim only. Without `allow-same-origin`
        // the frame keeps an opaque origin, so mail HTML can never reach the app
        // document even if sanitizing ever missed something (P9.2).
        sandbox="allow-scripts"
        srcDoc={srcdoc}
        // Clicking into a message makes it the one Cmd+F searches (P9.3).
        onFocus={() => focusFinder(messageId)}
        style={{
          width: '100%',
          maxWidth: '100%',
          height: height ?? 160,
          border: 'none',
          display: 'block',
          overflow: 'hidden',
          borderRadius: 8,
        }}
        scrolling="auto"
      />
      {hoverHref && (
        <div
          style={{
            position: 'absolute',
            bottom: 4,
            left: 4,
            background: 'var(--n10)',
            color: 'var(--n0)',
            fontSize: 11,
            padding: '2px 8px',
            borderRadius: 4,
            maxWidth: '80%',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            whiteSpace: 'nowrap',
          }}
        >
          {hoverHref}
        </div>
      )}
    </div>
  );
}
