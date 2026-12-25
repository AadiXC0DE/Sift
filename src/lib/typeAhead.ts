import { useLayoutEffect } from 'react';

let kept = '';

/** Stands in for a field that is still loading and keeps what is typed. */
export function KeepTyping(): null {
  useLayoutEffect(() => {
    kept = '';
    const keep = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey || e.isComposing) return;
      if (e.key === 'Backspace') kept = kept.slice(0, -1);
      else if (e.key.length === 1) kept += e.key;
      else return;
      // The mailbox behind it must not take these for shortcuts.
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener('keydown', keep, true);
    return () => window.removeEventListener('keydown', keep, true);
  }, []);
  return null;
}

/** What was typed before the field was there, once. */
export function takeTyped(): string {
  const text = kept;
  kept = '';
  return text;
}
