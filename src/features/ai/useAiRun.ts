import { useCallback, useEffect, useRef, useState } from 'react';
import { readSiftError, type SiftError } from '../../lib/siftError';
import { ai, type AiEvent, type AiOutput, type AiSource, type AiTask } from './ipc';

type Finished = AiOutput & { searches: string[] };

export interface AiRun {
  state: 'idle' | 'running' | 'done' | 'failed';
  /** Text so far; the final text once done. */
  text: string;
  searches: string[];
  /** While running: everything that was read. When done: what is cited. */
  sources: AiSource[];
  error: SiftError | null;
}

const IDLE: AiRun = { state: 'idle', text: '', searches: [], sources: [], error: null };

/** One request at a time. Starting again, stopping or unmounting cancels it. */
export function useAiRun(): AiRun & {
  start: (task: AiTask, onText?: (text: string) => void) => Promise<Finished | null>;
  stop: () => void;
  reset: () => void;
} {
  const [run, setRun] = useState<AiRun>(IDLE);
  const current = useRef<string | null>(null);

  const cancel = useCallback(() => {
    const id = current.current;
    current.current = null;
    if (id) void ai.cancel(id).catch(() => {});
  }, []);
  useEffect(() => cancel, [cancel]);

  const start = useCallback(
    async (task: AiTask, onText?: (text: string) => void): Promise<Finished | null> => {
      cancel();
      const id = crypto.randomUUID();
      current.current = id;
      setRun({ ...IDLE, state: 'running' });
      let text = '';
      let searches: string[] = [];
      const onEvent = (event: AiEvent) => {
        if (current.current !== id) return;
        if (event.kind === 'text') {
          text += event.delta;
          setRun((r) => ({ ...r, text }));
          onText?.(text);
        } else if (event.kind === 'searching') {
          searches = event.searches;
          setRun((r) => ({ ...r, searches }));
        } else if (event.kind === 'sources') setRun((r) => ({ ...r, sources: event.sources }));
      };
      try {
        const output = await ai.run(id, task, onEvent);
        if (current.current !== id) return null;
        current.current = null;
        setRun((r) => ({ ...r, state: 'done', text: output.text, sources: output.sources ?? [] }));
        return { ...output, searches };
      } catch (e) {
        if (current.current !== id) return null;
        current.current = null;
        setRun((r) => ({ ...r, state: 'failed', error: readSiftError(e) }));
        return null;
      }
    },
    [cancel],
  );
  const reset = useCallback(() => {
    cancel();
    setRun(IDLE);
  }, [cancel]);
  return { ...run, start, stop: reset, reset };
}
