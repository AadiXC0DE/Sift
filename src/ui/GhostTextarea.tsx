import { useRef, type KeyboardEvent } from 'react';

/** What is left of an offer after what was typed. Other words end it. */
export const restOf = (offer: string, value: string): string =>
  offer.startsWith(value) ? offer.slice(value.length) : '';

/**
 * A text field that grows with its text and can offer more of it in grey, with
 * the look and the keys of the message editor (`features/compose/ghost.ts`).
 * What is offered is no part of the value until it is taken.
 */
export function GhostTextarea({
  value,
  onChange,
  offer,
  waiting,
  onSettled,
  ...props
}: {
  value: string;
  onChange: (value: string) => void;
  /** The whole text as it would be, or nothing. */
  offer: string;
  /** Something to offer is on its way. */
  waiting: boolean;
  /** The offer is over: taken, typed over or sent away. */
  onSettled: () => void;
  'aria-label': string;
  placeholder?: string;
  maxLength?: number;
}) {
  const field = useRef<HTMLTextAreaElement>(null);
  const rest = restOf(offer, value);

  /** Written as if it was typed, so undo takes it back. */
  const write = (text: string) => {
    const el = field.current!;
    el.focus();
    el.setSelectionRange(value.length, value.length);
    if (!document.execCommand?.('insertText', false, text)) onChange(value + text);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.nativeEvent.isComposing || e.altKey || e.shiftKey || (!rest && !waiting)) return;
    const command = e.metaKey || e.ctrlKey;
    if (e.key === 'Tab' && !command) {
      e.preventDefault();
      if (rest) write(rest);
    } else if (e.key === 'ArrowRight' && command && rest && field.current!.selectionStart === value.length) {
      e.preventDefault();
      write(/^(?:\n+|[^\S\n]*\S+)/.exec(rest)?.[0] ?? rest);
    }
  };

  return (
    <div className="sift-ghost-field">
      {/* The same text in the same place gives the field its height. */}
      <div aria-hidden="true">
        {value || (rest || waiting ? '' : props.placeholder)}
        {(rest || waiting) && (
          <span className="sift-ghost">
            {rest}
            <kbd data-waiting={waiting}>{waiting ? '…' : 'Tab'}</kbd>
          </span>
        )}
        {'​'}
      </div>
      <textarea
        {...props}
        ref={field}
        rows={1}
        // The offer stands where the hint would.
        placeholder={rest || waiting ? '' : props.placeholder}
        value={value}
        onKeyDown={onKeyDown}
        onChange={(e) => {
          const next = e.target.value;
          onChange(next);
          if ((offer || waiting) && !restOf(offer, next)) onSettled();
        }}
      />
      <span role="status" className="sr-only">
        {rest && !waiting ? `Suggestion: ${rest.trim()}. Press Tab to use it.` : ''}
      </span>
    </div>
  );
}
