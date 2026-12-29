import { useEffect, useRef, useState } from 'react';
import { Button } from '../../ui/Button';

/** An address as it is typed, made into one that opens. */
export function linkHref(typed: string): string {
  const text = typed.trim();
  if (!text || /^([a-z][a-z0-9+-]*:|[/#])/i.test(text)) return text;
  return /^[^\s/@]+@[^\s/@]+$/.test(text) ? `mailto:${text}` : `https://${text}`;
}

/** Where a link goes, asked for under its button. */
export function LinkPopover({
  href,
  onApply,
  onClose,
}: {
  href: string;
  /** Nothing takes the link away. */
  onApply: (href: string) => void;
  onClose: () => void;
}) {
  const [url, setUrl] = useState(href);
  const root = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    // The button above closes it itself.
    const onDown = (e: PointerEvent) => {
      if (!root.current?.parentElement?.contains(e.target as Node)) close.current();
    };
    document.addEventListener('pointerdown', onDown);
    return () => document.removeEventListener('pointerdown', onDown);
  }, []);
  return (
    <div ref={root} className="sift-link-popover" role="group" aria-label="Link address">
      <input
        className="sift-field"
        autoFocus
        value={url}
        onChange={(e) => setUrl(e.target.value)}
        onFocus={(e) => e.target.select()}
        onKeyDown={(e) => {
          if (e.key !== 'Enter' || e.ctrlKey || e.metaKey) return;
          e.preventDefault();
          onApply(linkHref(url));
        }}
        placeholder="Paste or type an address"
        aria-label="Link URL"
      />
      {href && (
        <Button size="sm" variant="ghost" onClick={() => onApply('')}>
          Remove
        </Button>
      )}
      <Button size="sm" variant="primary" disabled={!url.trim()} onClick={() => onApply(linkHref(url))}>
        {href ? 'Change' : 'Add link'}
      </Button>
    </div>
  );
}
