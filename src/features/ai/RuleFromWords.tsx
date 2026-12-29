import { useEffect, useRef, useState } from 'react';
import { Button } from '../../ui/Button';
import { AiError } from './AiError';
import type { RuleIdea } from './ipc';
import { useAiRun } from './useAiRun';

/**
 * Say what a rule should do. The AI only fills in the form: nothing happens
 * before the user has read it and saved it. `wish` comes from the command
 * palette, and is worked out at once.
 */
export function RuleFromWords({
  labels,
  wish: given,
  onIdea,
}: {
  labels: string[];
  wish?: string | null;
  onIdea: (idea: RuleIdea) => void;
}) {
  const [wish, setWish] = useState(given ?? '');
  const run = useAiRun();
  const running = run.state === 'running';
  const ask = async () => {
    const output = await run.start({ kind: 'rule', wish: wish.trim(), labels });
    if (!output?.rule) return;
    setWish('');
    onIdea(output.rule);
  };
  const askRef = useRef(ask);
  askRef.current = ask;
  useEffect(() => {
    if (!given) return;
    // Not twice when React mounts it twice.
    const soon = setTimeout(() => void askRef.current(), 0);
    return () => clearTimeout(soon);
  }, [given]);
  return (
    <form
      className="sift-rule-wish"
      onSubmit={(e) => {
        e.preventDefault();
        void ask();
      }}
    >
      <div>
        <input
          className="sift-field"
          value={wish}
          onChange={(e) => setWish(e.target.value)}
          aria-label="Describe a rule"
          placeholder="Describe it: “When a client asks for an invoice, label it Invoices”"
          disabled={running}
        />
        <Button type="submit" style={{ height: 32 }} disabled={running || !wish.trim()}>
          {running ? 'Working…' : 'Fill in'}
        </Button>
      </div>
      {run.error && <AiError error={run.error} onRetry={() => void ask()} />}
    </form>
  );
}
