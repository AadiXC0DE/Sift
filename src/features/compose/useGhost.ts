import { useCallback, useEffect, useRef } from 'react';
import type { Editor } from '@tiptap/react';
import { useAiRun } from '../ai/useAiRun';
import {
  acceptGhost,
  acceptWord,
  atEnd,
  ghostText,
  hasGhost,
  hideGhost,
  join,
  showGhost,
  typed,
} from './ghost';
import type { DraftContext } from './WriteBar';

/**
 * Text on offer in a message. Tab takes it, and in an empty reply asks for it.
 * ⌘→ takes one word, and at the end of a text asks for what comes next.
 * Otherwise Tab moves on, as it does everywhere: people send with Tab, Enter.
 */
export function useGhost({
  editor,
  enabled,
  replying,
  context,
  onWritten,
}: {
  editor: Editor | null;
  enabled: boolean;
  replying: boolean;
  context: () => DraftContext;
  /** Text went into the message. */
  onWritten: (text: string) => void;
}) {
  const run = useAiRun();
  const latest = useRef({ enabled, replying, context, onWritten });
  latest.current = { enabled, replying, context, onWritten };
  const asking = useRef(false);
  /** Escape was the answer to an offer, so Tab leaves this message now. */
  const declined = useRef(false);
  const { start, reset } = run;

  const dismiss = useCallback(() => {
    asking.current = false;
    declined.current = true;
    reset();
    if (editor && !editor.isDestroyed) hideGhost(editor);
  }, [editor, reset]);

  /**
   * Ask for text to offer. False when there is nothing to go on from. With a
   * wish the user has already said yes, so the text is written when it is done.
   */
  const ask = useCallback(
    (wish = ''): boolean => {
      if (!editor || !latest.current.enabled) return false;
      const before = typed(editor.state.doc);
      if (!before && !wish && !latest.current.replying) return false;
      const about = latest.current.context();
      const whole = !before;
      const offer = (text: string, waiting: boolean) => {
        if (asking.current && !editor.isDestroyed) {
          showGhost(editor, whole ? text.trimStart() : join(before, text), waiting);
        }
      };
      asking.current = true;
      offer('', true);
      void start(
        whole
          ? { kind: 'draft', ...about, wish, currentText: '' }
          : { kind: 'continue', ...about, currentText: before },
        (text) => offer(text, true),
      ).then((output) => {
        if (output?.text) offer(output.text, false);
        else if (asking.current && !editor.isDestroyed) hideGhost(editor);
        asking.current = false;
        if (wish && output?.text) latest.current.onWritten(acceptGhost(editor));
      });
      return true;
    },
    [editor, start],
  );

  // Going another way than what is being written stops it.
  useEffect(() => {
    if (!editor) return;
    const changed = () => {
      if (asking.current && !hasGhost(editor)) {
        asking.current = false;
        reset();
      }
    };
    editor.on('update', changed);
    return () => {
      editor.off('update', changed);
    };
  }, [editor, reset]);

  /** True when the key was for this. */
  const onKey = (e: KeyboardEvent): boolean => {
    if (!editor || !enabled || e.isComposing || e.altKey) return false;
    const command = e.metaKey || e.ctrlKey;
    if (e.key === 'ArrowRight' && command && !e.shiftKey) {
      if (asking.current) return true;
      const offered = acceptWord(editor);
      if (!offered) return atEnd(editor.state) && typed(editor.state.doc) !== '' && ask();
      // All of it: what the user still has to fill in can be further on.
      onWritten(offered);
      return true;
    }
    if (e.key === 'Tab' && !e.shiftKey && !command) {
      if (asking.current) return true;
      if (ghostText(editor)) {
        onWritten(acceptGhost(editor));
        return true;
      }
      return !declined.current && !typed(editor.state.doc) && ask();
    }
    return false;
  };

  return { ask, dismiss, onKey, error: run.error, asking: run.state === 'running' };
}
