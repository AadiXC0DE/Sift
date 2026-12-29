/**
 * The real app in the window, with a made-up mailbox. It is loaded after the
 * page, only where it fits, and it can be shown what to do.
 */
import { paintTheme, type Theme } from '../../../src/features/themes/theme';
import { still, wait } from './motion';

const NEEDS = 900;
const ua = navigator.userAgent;
const platform = /Windows/.test(ua) ? 'windows' : /Linux|X11/.test(ua) ? 'linux' : 'macos';
const command = platform === 'macos' ? '⌘' : 'Ctrl';

const frame = document.createElement('iframe');
const box = document.querySelector<HTMLElement>('.window');
const plays = document.querySelector<HTMLElement>('.plays');
const keys = document.querySelector<HTMLElement>('.keys');

const app = () => frame.contentWindow as (Window & typeof globalThis) | null;
const page = () => frame.contentDocument!;

export function loadDemo(): void {
  if (!box || !plays || innerWidth < NEEDS || frame.isConnected) return;
  document.querySelectorAll('.plays kbd').forEach((k) => {
    if (k.textContent === 'Ctrl K') k.textContent = platform === 'macos' ? '⌘K' : 'Ctrl K';
  });
  frame.title = 'Sift with a made-up mailbox';
  frame.src = `/demo/index.html?scenario=demo&ai=1&ready=1&platform=${platform}`;
  frame.addEventListener('load', async () => {
    for (let i = 0; i < 80 && !page().querySelector('[data-testid="row-w-contract"]'); i++) await wait(50);
    const row = page().querySelector<HTMLElement>('[data-testid="row-w-contract"]');
    if (!row) return;
    const style = page().createElement('style');
    style.textContent =
      '.sift-learn-keys { display: none !important } * { overscroll-behavior: auto !important }';
    page().head.append(style);
    follow();
    row.click();
    await wait(350);
    box.dataset.ready = '';
    if (theme) reveal();
    // Whoever takes over is not talked over.
    app()?.addEventListener('pointerdown', (e) => e.isTrusted && stop(), true);
    app()?.addEventListener('keydown', (e) => e.isTrusted && stop(), true);
  });
  box.append(frame);
  enter(box);
}

/**
 * Put the app in the place of its picture. Never by itself: only when somebody
 * uses it, plays something or picks a theme. The picture was taken of this very
 * page, so nothing else changes.
 */
export function reveal(): void {
  if (box && 'ready' in box.dataset) box.dataset.live = '';
}
async function ready(): Promise<boolean> {
  loadDemo();
  for (let i = 0; i < 200 && !('ready' in box!.dataset); i++) await wait(50);
  return 'ready' in box!.dataset;
}

/** From now on it may take the focus (see scripts/site-demo.mjs). */
const awake = () => Object.assign(app()!, { awake: true });

/**
 * The wheel belongs to the page until somebody clicks into the app, and again
 * once the pointer has left it. Otherwise nobody gets past the window.
 */
function enter(box: HTMLElement): void {
  box.addEventListener('click', async (e) => {
    if ('used' in box.dataset || !(await ready())) return;
    reveal();
    box.dataset.used = '';
    awake();
    stop();
    const r = frame.getBoundingClientRect();
    const [x, y] = [e.clientX - r.left, e.clientY - r.top];
    const target = page().elementFromPoint(x, y) as HTMLElement | null;
    const w = app()!;
    const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, view: w };
    w.focus();
    target?.closest<HTMLElement>('button, a, input, textarea, [tabindex]')?.focus({ preventScroll: true });
    for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']) {
      const Kind = type.startsWith('pointer') ? w.PointerEvent : w.MouseEvent;
      target?.dispatchEvent(new Kind(type, init));
    }
  });
  box.addEventListener('mouseleave', () => delete box.dataset.used);
  // What a click would do, said next to the pointer.
  const hint = box.querySelector<HTMLElement>('.hint');
  box.addEventListener('pointermove', (e) => {
    const r = box.getBoundingClientRect();
    hint?.style.setProperty(
      'transform',
      `translate(${e.clientX - r.left + 16}px, ${e.clientY - r.top + 18}px)`,
    );
  });
}

/** Light and dark, and the theme somebody picked, go for the app as well. */
let theme: Theme | null = null;
let dark = false;
export function dress(next: Theme | null, isDark: boolean): void {
  theme = next;
  dark = isDark;
  follow();
}
function follow(): void {
  const root = frame.contentDocument?.documentElement;
  if (!root?.dataset.accent) return;
  root.dataset.theme = dark ? 'dark' : 'light';
  paintTheme(root, theme, dark);
}

/* Showing what to do ------------------------------------------------------- */
let run = 0;
class Stopped extends Error {}

function stop(): void {
  run++;
  plays?.querySelectorAll('[data-playing]').forEach((b) => b.removeAttribute('data-playing'));
}

function player(id: number) {
  const alive = () => {
    if (run !== id) throw new Stopped();
  };
  const pause = async (ms: number) => {
    await wait(still ? Math.min(ms, 120) : ms);
    alive();
  };
  const find = async (what: string, words?: RegExp): Promise<HTMLElement> => {
    for (let i = 0; i < 100; i++) {
      const found = [...page().querySelectorAll<HTMLElement>(what)].find(
        (e) => !words || words.test(e.textContent ?? ''),
      );
      if (found) return found;
      await pause(60);
    }
    throw new Error(`demo: no ${what}`);
  };
  const press = async (key: string, shown: string | null = key, ctrl = false) => {
    if (shown && keys) {
      const cap = document.createElement('span');
      cap.textContent = shown;
      keys.append(cap);
      void cap.offsetWidth;
      cap.dataset.on = '';
      setTimeout(() => delete cap.dataset.on, 700);
      setTimeout(() => cap.remove(), 1000);
      await pause(260);
    }
    const w = app()!;
    const target = page().activeElement ?? page().body;
    const mac = platform === 'macos';
    const init = {
      key,
      bubbles: true,
      cancelable: true,
      composed: true,
      ctrlKey: ctrl && !mac,
      metaKey: ctrl && mac,
    };
    target.dispatchEvent(new w.KeyboardEvent('keydown', init));
    target.dispatchEvent(new w.KeyboardEvent('keyup', init));
    await pause(120);
  };
  const type = async (field: HTMLElement, text: string) => {
    const w = app()!;
    const input = field as HTMLInputElement;
    const set = Object.getOwnPropertyDescriptor(w.HTMLInputElement.prototype, 'value')!.set!;
    input.focus({ preventScroll: true });
    for (let i = 1; i <= text.length; i++) {
      set.call(input, text.slice(0, i));
      input.dispatchEvent(new w.Event('input', { bubbles: true }));
      await pause(still ? 0 : 26 + Math.random() * 26);
    }
  };
  /** Back to the open contract in the inbox, whatever is on screen. */
  const reset = async () => {
    for (let i = 0; i < 4; i++) await press('Escape', null);
    await press('g', null);
    await press('i', null);
    (await find('[data-testid="row-w-contract"]')).click();
    page().body.focus();
    await pause(420);
  };
  return { pause, find, press, type, reset };
}

type Player = ReturnType<typeof player>;
const PLAYS: Record<string, { ms: number; do: (p: Player) => Promise<void> }> = {
  yes: {
    ms: 6600,
    do: async (p) => {
      await p.press('g', 'G');
      await p.press('c', 'C');
      await p.find('.sift-for-you-item[data-current]');
      await p.pause(900);
      // What was sent the last time is gone, as it should be.
      const left = ['w-review', 'h-mum'].map((id) => `[data-testid="for-you-${id}"]`);
      const card = left.find((c) => page().querySelector(c)) ?? '.sift-for-you-item[data-current]';
      (await p.find(`${card} .sift-for-you-what`)).click();
      await p.pause(1700);
      if (card.startsWith('[')) (await p.find(`${card} footer button`, /^Send$/)).click();
      await p.pause(1500);
    },
  },
  do: {
    ms: 6400,
    do: async (p) => {
      await p.press('k', `${command} K`, true);
      const field = await p.find('.sift-palette input');
      await p.type(field, 'archive the newsletters I never opened');
      await p.pause(300);
      await p.press('Enter', 'Enter');
      await p.find('.sift-wish-do');
      await p.pause(1500);
    },
  },
  ask: {
    ms: 8600,
    do: async (p) => {
      await p.press('/', '/');
      const field = await p.find('input[aria-label="Search"]');
      await p.type(field, 'How much did we pay Print Works in the last year?');
      await p.pause(300);
      await p.press('Enter', 'Enter');
      await p.find('.sift-ledger');
      await p.pause(1400);
      // The message one of them is from.
      (await p.find('.sift-ledger-line', /Posters/)).click();
      await p.pause(900);
    },
  },
  meet: {
    ms: 7000,
    do: async (p) => {
      await p.press('g', 'G');
      await p.press('w', 'W');
      (await p.find('button', /Quarter numbers/)).click();
      await p.pause(700);
      (await p.find('button', /^Prepare$/)).click();
      await p.find('.sift-cite');
      await p.pause(1400);
    },
  },
};

plays?.querySelectorAll<HTMLButtonElement>('[data-play]').forEach((button) =>
  button.addEventListener('click', async () => {
    const play = PLAYS[button.dataset.play!];
    stop();
    const id = ++run;
    const p = player(id);
    button.style.setProperty('--play', `${play.ms}ms`);
    // Out of sight it would play to nobody.
    const seen = box!.getBoundingClientRect();
    if (seen.top < 0 || seen.bottom > innerHeight + 120) {
      scrollTo({ top: scrollY + seen.top - 72, behavior: still ? 'auto' : 'smooth' });
    }
    if (!(await ready()) || run !== id) return;
    reveal();
    awake();
    void button.offsetWidth;
    button.dataset.playing = '';
    try {
      await p.reset();
      await play.do(p);
    } catch (e) {
      if (!(e instanceof Stopped)) throw e;
    } finally {
      if (run === id) button.removeAttribute('data-playing');
    }
  }),
);
