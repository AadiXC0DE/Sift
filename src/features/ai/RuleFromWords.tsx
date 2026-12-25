import { useState } from 'react';
import { Button } from '../../ui/Button';
import { AiError } from './AiError';
import type { RuleIdea } from './ipc';
import { useAiRun } from './useAiRun';

/**
 * Say what a rule should do. The AI only fills in the form: the rule it makes
 * runs without any AI, and only after the user has read and saved it.
 */
export function RuleFromWords({ labels, onIdea }: { labels: string[]; onIdea: (idea: RuleIdea) => void }) {
  const [wish, setWish] = useState('');
  const run = useAiRun();
  const running = run.state === 'running';
  const ask = async () => {
    const output = await run.start({ kind: 'rule', wish: wish.trim(), labels });
    if (!output?.rule) return;
    setWish('');
    onIdea(output.rule);
  };
  return (
    <form
      className="sift-rule-wish"
      style={{ marginTop: 10 }}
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
          placeholder="Or describe it: “archive receipts from my bank”"
          disabled={running}
        />
        <Button type="submit" size="sm" style={{ height: 32 }} disabled={running || !wish.trim()}>
          {running ? 'Working…' : 'Fill in'}
        </Button>
      </div>
      {run.error && <AiError error={run.error} onRetry={() => void ask()} />}
    </form>
  );
}
