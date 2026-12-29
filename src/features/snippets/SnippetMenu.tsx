import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { Editor } from '@tiptap/react';
import type { Snippet } from '../../app/ipc/types';
import { SnippetText } from './SnippetText';
import { matchSnippets, useSnippets, type SnippetContext } from './snippetsStore';

import '../../styles/snippets.css';

interface Trigger {
  query: string;
  from: number;
  to: number;
  left: number;
  top: number;
  bottom: number;
}

/** `;name` directly before the caret, at the start of a word. */
function readTrigger(editor: Editor): Trigger | null {
  const { selection, doc } = editor.state;
  if (!selection.empty || !editor.isFocused) return null;
  const { $from, from } = selection;
  const before = doc.textBetween($from.start(), from, '\n', '￼');
  const match = /(?:^|\s);([\w-]{0,40})$/.exec(before);
  if (!match) return null;
  const at = editor.view.coordsAtPos(from);
  return {
    query: match[1],
    from: from - match[1].length - 1,
    to: from,
    left: at.left,
    top: at.top,
    bottom: at.bottom,
  };
}

/** Completion list for snippets, opened by typing `;` in the message. */
export function SnippetMenu({
  editor,
  context,
  onPick,
  onInserted,
  onLayer,
}: {
  editor: Editor;
  /** Who it is written to and by, to show it filled in. */
  context: () => SnippetContext;
  /** What it becomes in this message, as HTML. */
  onPick: (snippet: Snippet) => string;
  onInserted?: () => void;
  /** Tells the composer that Escape is for this list while it is open. */
  onLayer: (key: string, open: boolean, dismiss: () => void) => void;
}) {
  const snippets = useSnippets((s) => s.snippets);
  const [trigger, setTrigger] = useState<Trigger | null>(null);
  const [index, setIndex] = useState(0);
  // Escape hides the list for this `;` only.
  const dismissed = useRef<number | null>(null);
  const matches = useMemo(() => (trigger ? matchSnippets(snippets, trigger.query) : []), [trigger, snippets]);
  const open = matches.length > 0;

  useEffect(() => {
    void useSnippets.getState().load();
    const update = () => {
      const next = readTrigger(editor);
      if (!next) dismissed.current = null;
      setTrigger(next && dismissed.current !== next.from ? next : null);
      setIndex(0);
    };
    const close = () => setTrigger(null);
    editor.on('transaction', update);
    editor.on('blur', close);
    return () => {
      editor.off('transaction', update);
      editor.off('blur', close);
    };
  }, [editor]);

  const insert = (s: Snippet) => {
    if (!trigger) return;
    editor.chain().focus().insertContentAt({ from: trigger.from, to: trigger.to }, onPick(s)).run();
    onInserted?.();
  };
  const latest = useRef({ insert, matches, index });
  latest.current = { insert, matches, index };

  const from = trigger?.from ?? null;
  useLayoutEffect(() => {
    onLayer('snippets', open, () => {
      dismissed.current = from;
      setTrigger(null);
    });
    return () => onLayer('snippets', false, () => {});
  }, [open, from, onLayer]);

  useEffect(() => {
    if (!open) return;
    // Capture on the document: the list outranks the editor and the composer's
    // own Enter handling while it is showing. Escape comes by `onLayer`.
    const onKey = (e: KeyboardEvent) => {
      const { insert, matches, index } = latest.current;
      if (e.metaKey || e.ctrlKey || e.altKey || e.isComposing) return;
      if (e.key === 'ArrowDown') setIndex((index + 1) % matches.length);
      else if (e.key === 'ArrowUp') setIndex((index + matches.length - 1) % matches.length);
      else if (e.key === 'Enter' || e.key === 'Tab') insert(matches[index]);
      else return;
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [open]);

  if (!open || !trigger) return null;
  // Above the line where there is no room for it below.
  const below = trigger.bottom + matches.length * 34 + 160 < window.innerHeight;
  // The sheet is transformed, which would make `position: fixed` relative to it.
  return createPortal(
    <div
      className="sift-snippets"
      style={{
        left: Math.min(trigger.left, window.innerWidth - 356),
        ...(below ? { top: trigger.bottom + 6 } : { bottom: window.innerHeight - trigger.top + 6 }),
      }}
    >
      <div role="listbox" aria-label="Snippets">
        {matches.map((s, i) => (
          <div
            key={s.name}
            role="option"
            aria-selected={i === index}
            className="sift-menu-row"
            data-selected={i === index}
            onMouseEnter={() => setIndex(i)}
            // Keep the caret where it is: a click must not blur the editor.
            onMouseDown={(e) => {
              e.preventDefault();
              insert(s);
            }}
          >
            {s.name}
            <span>{s.subject || s.body}</span>
          </div>
        ))}
      </div>
      {matches[index] && (
        <p aria-hidden="true">
          <SnippetText text={matches[index].body} context={context()} />
        </p>
      )}
    </div>,
    document.body,
  );
}
