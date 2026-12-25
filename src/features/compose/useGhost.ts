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
 * Tab, in a message: take what is offered in grey, or ask for it. An empty
 * reply gets a whole suggestion, anything else gets its next words.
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
  const { start, reset } = run;

  const dismiss = useCallback(() => {
    asking.current = false;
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
    if (e.key === 'ArrowRight' && command && !asking.current) {
      if (!acceptWord(editor)) return false;
      onWritten('');
    } else if (e.key === 'Tab' && !e.shiftKey && !command) {
      if (asking.current) return true;
      if (ghostText(editor)) onWritten(acceptGhost(editor));
      // In a list Tab indents, and in the middle of a text it moves on.
      else return atEnd(editor.state) && !editor.isActive('listItem') && ask();
    } else return false;
    return true;
  };

  return { ask, dismiss, onKey, error: run.error, asking: run.state === 'running' };
}
