import { useCallback, useEffect, useRef } from 'react';
import type { Editor } from '@tiptap/react';
import type { AiFact } from '../ai/ipc';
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

/** Long enough to be a stop, short enough to help before the user goes on. */
const PAUSE_MS = 450;
/** What follows a finished sentence is up to the user. ⌘→ asks for it. */
const FINISHED = /[.!?:;…]['"”’)]*\s*$|\n\s*$/;
/** Fewer letters than this could go anywhere. */
const FEWEST = 12;
/** This many offers in a row that were typed over: they are only in the way. */
const PASSED_OVER = 5;

/**
 * Text on offer in a message. Tab takes it, and in an empty reply asks for it.
 * ⌘→ takes one word, and at the end of a text asks for what comes next.
 * Otherwise Tab moves on, as it does everywhere: people send with Tab, Enter.
 */
export function useGhost({
  editor,
  enabled,
  replying,
  whileWriting,
  context,
  onWritten,
  onFacts,
}: {
  editor: Editor | null;
  enabled: boolean;
  replying: boolean;
  /** Offer the next words at a pause, without being asked. */
  whileWriting: boolean;
  context: () => DraftContext;
  /** Text went into the message. `whole` when all of it is from the AI. */
  onWritten: (text: string, whole: boolean) => void;
  /** What is on offer has these facts from other mail. */
  onFacts: (facts: AiFact[]) => void;
}) {
  const run = useAiRun();
  const latest = useRef({ enabled, replying, context, onWritten, onFacts });
  latest.current = { enabled, replying, context, onWritten, onFacts };
  const asking = useRef(false);
  /** Escape was the answer to an offer, so Tab leaves this message now. */
  const declined = useRef(false);
  const { start, reset } = run;
  // Of its own, and silent: nobody asked, so nobody waits and nothing failed.
  const { start: look, reset: stopLooking } = useAiRun();
  const passedOver = useRef(0);

  const dismiss = useCallback(() => {
    asking.current = false;
    declined.current = true;
    reset();
    stopLooking();
    if (editor && !editor.isDestroyed) hideGhost(editor);
  }, [editor, reset, stopLooking]);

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
        if (asking.current && output?.facts) latest.current.onFacts(output.facts);
        asking.current = false;
        if (wish && output?.text) latest.current.onWritten(acceptGhost(editor), whole);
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

  // The next words, offered at a pause. Going on writing passes them over.
  useEffect(() => {
    if (!editor || !whileWriting) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let last = '';
    let offered = false;
    const pause = async () => {
      const before = typed(editor.state.doc);
      const ready =
        latest.current.enabled &&
        editor.isFocused &&
        !editor.view.composing &&
        !asking.current &&
        !declined.current &&
        passedOver.current < PASSED_OVER;
      if (!ready || before === last || before.trim().length < FEWEST || FINISHED.test(before)) return;
      if (hasGhost(editor) || !atEnd(editor.state)) return;
      last = before;
      const output = await look({
        kind: 'continue',
        ...latest.current.context(),
        currentText: before,
        brief: true,
      });
      const still = !editor.isDestroyed && typed(editor.state.doc) === before && atEnd(editor.state);
      if (!output?.text || !still || hasGhost(editor) || asking.current) return;
      offered = true;
      showGhost(editor, join(before, output.text));
    };
    const changed = ({ transaction }: { transaction: { docChanged: boolean } }) => {
      if (!transaction.docChanged) return;
      clearTimeout(timer);
      stopLooking();
      if (offered && !hasGhost(editor)) {
        offered = false;
        passedOver.current += 1;
      }
      timer = setTimeout(() => void pause(), PAUSE_MS);
    };
    editor.on('update', changed);
    return () => {
      clearTimeout(timer);
      editor.off('update', changed);
    };
  }, [editor, whileWriting, look, stopLooking]);

  /** True when the key was for this. */
  const onKey = (e: KeyboardEvent): boolean => {
    if (!editor || !enabled || e.isComposing || e.altKey) return false;
    const command = e.metaKey || e.ctrlKey;
    if (e.key === 'ArrowRight' && command && !e.shiftKey) {
      if (asking.current) return true;
      const offered = acceptWord(editor);
      if (!offered) return atEnd(editor.state) && typed(editor.state.doc) !== '' && ask();
      // All of it: what the user still has to fill in can be further on.
      onWritten(offered, false);
      return true;
    }
    if (e.key === 'Tab' && !e.shiftKey && !command) {
      if (asking.current) return true;
      if (ghostText(editor)) {
        // Taken, so they are worth offering.
        passedOver.current = -1;
        const whole = !typed(editor.state.doc);
        onWritten(acceptGhost(editor), whole);
        return true;
      }
      return !declined.current && !typed(editor.state.doc) && ask();
    }
    return false;
  };

  const asks = run.state === 'running';
  // Until the first words are there.
  const searches = asks && !run.text ? run.searches : [];
  return { ask, dismiss, onKey, error: run.error, asking: asks, searches };
}
