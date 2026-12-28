import { useEffect, useRef, useState } from 'react';
import type { Editor } from '@tiptap/react';
import { Button } from '../../ui/Button';
import { Spinner } from '../../ui/Spinner';
import { AiError } from '../ai/AiError';
import type { AiFact, AiTask } from '../ai/ipc';
import { useAiRun } from '../ai/useAiRun';
import { typed } from './ghost';
import { LiveRange, ownRange, ownSelection, textIn, type TextRange } from './ownText';

const CHANGES = [
  { label: 'Shorter', change: 'Make it clearly shorter.' },
  { label: 'Clearer', change: 'Make it easier to understand.' },
  { label: 'Friendlier', change: 'Make it warmer, without exaggerating.' },
  { label: 'More formal', change: 'Make it more formal.' },
  { label: 'Fix mistakes', change: 'Only correct spelling, grammar and punctuation.' },
];

/** Everything about the message a draft needs, read when the user asks. */
export type DraftContext = Omit<Extract<AiTask, { kind: 'draft' }>, 'kind' | 'wish' | 'currentText'>;

/**
 * Draft and rewrite, in one bar above the message. With text selected it
 * changes the selection; otherwise it writes, then changes what it wrote.
 */
export function WriteBar({
  editor,
  replying,
  context,
  onDone,
  onBusy,
  onClose,
}: {
  editor: Editor;
  replying: boolean;
  context: () => DraftContext;
  /** Writing is over: with this text, or with none and the old text back. */
  onDone: (text: string, facts?: AiFact[]) => void;
  /** How to stop while it writes, or null. Nothing else may change the message then. */
  onBusy: (stop: (() => void) | null) => void;
  onClose: () => void;
}) {
  const run = useAiRun();
  const [wish, setWish] = useState('');
  const live = useRef<LiveRange | null>(null);
  const [undo, setUndo] = useState<LiveRange | null>(null);
  // With something there already, it is about changing that.
  const [written, setWritten] = useState(() => typed(editor.state.doc) !== '');
  const last = useRef<() => void>(() => {});
  const input = useRef<HTMLInputElement>(null);
  const running = run.state === 'running';
  const chosen = ownSelection(editor);
  // After a draft its first gap is selected to be typed over. That is not a
  // request to rewrite two words.
  const selected = chosen != null && !/^\[[^\]]*\]$/.test(textIn(editor.state.doc, chosen));
  const rewriting = selected || written;

  const perform = async (task: AiTask, range: TextRange) => {
    setUndo(null);
    const target = new LiveRange(editor, range);
    live.current = target;
    onBusy(() => stopRef.current());
    // At most one update per frame, however fast text arrives.
    let frame = 0;
    let shown = '';
    const output = await run.start(task, (text) => {
      shown = text;
      frame ||= requestAnimationFrame(() => {
        frame = 0;
        if (live.current === target) target.show(shown);
      });
    });
    cancelAnimationFrame(frame);
    if (live.current !== target) return;
    live.current = null;
    onBusy(null);
    if (!output?.text) {
      target.restore();
      return onDone('');
    }
    target.finish(output.text);
    setUndo(target);
    setWritten(true);
    setWish('');
    onDone(output.text, task.kind === 'draft' ? (output.facts ?? []) : undefined);
  };

  const stop = () => {
    const target = live.current;
    live.current = null;
    run.stop();
    if (!target) return;
    target.restore();
    onBusy(null);
    onDone('');
  };
  const stopRef = useRef(stop);
  stopRef.current = stop;
  useEffect(
    () => () => {
      if (live.current && !editor.isDestroyed) stopRef.current();
    },
    [editor],
  );

  // Undo here means undoing the writing, so it ends with the next edit.
  useEffect(() => {
    if (!undo) return;
    const forget = () => setUndo(null);
    editor.on('update', forget);
    return () => {
      editor.off('update', forget);
    };
  }, [editor, undo]);

  // Ready to type when the bar opens. Later the message keeps the focus.
  useEffect(() => input.current?.focus(), []);

  // Trying again starts over from the message as it is now.
  const draft = () => {
    last.current = draft;
    const range = ownRange(editor.state.doc);
    const currentText = textIn(editor.state.doc, range);
    void perform({ kind: 'draft', ...context(), wish: wish.trim(), currentText }, range);
  };
  const rewrite = (change: string) => {
    last.current = () => rewrite(change);
    const range = (selected && chosen) || ownRange(editor.state.doc);
    const text = textIn(editor.state.doc, range);
    if (!text) return;
    void perform({ kind: 'rewrite', accountId: context().accountId, text, change }, range);
  };

  return (
    <div className="sift-write" role="group" aria-label={rewriting ? 'Rewrite' : 'Draft'}>
      {running ? (
        <div>
          <span className="sift-ai-wait" role="status">
            <Spinner size={12} />{' '}
            {rewriting
              ? 'Rewriting…'
              : run.searches.length && !run.text
                ? `Looking in your mail for “${run.searches[0].replace(/\b\w+:/g, '')}”`
                : 'Writing…'}
          </span>
          <Button size="sm" onClick={stop}>
            Stop
          </Button>
        </div>
      ) : (
        <>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              if (!rewriting) draft();
              else if (wish.trim()) rewrite(wish.trim());
            }}
          >
            <input
              ref={input}
              className="sift-field"
              value={wish}
              onChange={(e) => setWish(e.target.value)}
              aria-label={rewriting ? 'What to change' : 'What to say'}
              placeholder={
                rewriting
                  ? selected
                    ? 'How should the selected text change?'
                    : 'What should change?'
                  : replying
                    ? 'What do you want to say? Leave empty for a suggested reply'
                    : 'What do you want to say?'
              }
            />
            <Button
              type="submit"
              size="sm"
              variant="primary"
              disabled={(rewriting || !replying) && !wish.trim()}
            >
              {rewriting ? 'Rewrite' : 'Draft'}
            </Button>
            <Button type="button" size="sm" variant="ghost" onClick={onClose}>
              Done
            </Button>
          </form>
          {rewriting && (
            <div>
              {CHANGES.map((c) => (
                <button
                  key={c.label}
                  type="button"
                  className="sift-chip-btn"
                  // Keep the selection: this click must not blur the message.
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => rewrite(c.change)}
                >
                  {c.label}
                </button>
              ))}
              <span />
              {undo && (
                <button
                  type="button"
                  className="sift-text-btn"
                  onClick={() => {
                    undo.restore(true);
                    setUndo(null);
                    setWritten(typed(editor.state.doc) !== '');
                    input.current?.focus();
                  }}
                >
                  Undo
                </button>
              )}
            </div>
          )}
          {run.error && <AiError error={run.error} onRetry={() => last.current()} />}
        </>
      )}
    </div>
  );
}
