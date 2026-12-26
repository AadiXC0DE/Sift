import { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { Editor } from '@tiptap/react';
import type { Snippet } from '../../app/ipc/types';
import { matchSnippets, useSnippets } from './snippetsStore';

interface Trigger {
  query: string;
  from: number;
  to: number;
  left: number;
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
  return { query: match[1], from: from - match[1].length - 1, to: from, left: at.left, bottom: at.bottom };
}

/** Completion list for snippets, opened by typing `;` in the message. */
export function SnippetMenu({
  editor,
  onPick,
  onInserted,
}: {
  editor: Editor;
  /** What it becomes in this message, as HTML. */
  onPick: (snippet: Snippet) => string;
  onInserted?: () => void;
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
  const latest = useRef({ insert, matches, index, trigger });
  latest.current = { insert, matches, index, trigger };

  useEffect(() => {
    if (!open) return;
    // Capture on the document: the list outranks the editor and the composer's
    // own Enter and Escape handling while it is showing.
    const onKey = (e: KeyboardEvent) => {
      const { insert, matches, index, trigger } = latest.current;
      if (e.metaKey || e.ctrlKey || e.altKey || e.isComposing) return;
      if (e.key === 'ArrowDown') setIndex((index + 1) % matches.length);
      else if (e.key === 'ArrowUp') setIndex((index + matches.length - 1) % matches.length);
      else if (e.key === 'Enter' || e.key === 'Tab') insert(matches[index]);
      else if (e.key === 'Escape') {
        dismissed.current = trigger?.from ?? null;
        setTrigger(null);
      } else return;
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [open]);

  if (!open || !trigger) return null;
  // The sheet is transformed, which would make `position: fixed` relative to it.
  return createPortal(
    <div
      className="sift-snippets"
      role="listbox"
      aria-label="Snippets"
      style={{ left: Math.min(trigger.left, window.innerWidth - 340), top: trigger.bottom + 6 }}
    >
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
          <span>{s.body}</span>
        </div>
      ))}
    </div>,
    document.body,
  );
}
