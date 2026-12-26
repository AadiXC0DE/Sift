import { Command as Cmdk } from 'cmdk';
import { formatRowDate } from '../../lib/dates';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { Kbd } from '../../ui/Kbd';
import { Spinner } from '../../ui/Spinner';
import { AiError } from '../ai/AiError';
import type { AiRun } from '../ai/useAiRun';
import { describeSteps } from '../actions/steps';
import { senderOf, type Change } from './wish';

/** What a sentence is about to change, before it does. */
export function WishPlan({
  run,
  change,
  onRetry,
  onDo,
}: {
  run: AiRun;
  change: Change | null;
  onRetry: () => void;
  onDo: () => void;
}) {
  if (run.error) {
    return (
      <div className="sift-wish">
        <AiError error={run.error} onRetry={onRetry} />
      </div>
    );
  }
  if (!change) {
    return (
      <p className="sift-wish sift-ai-wait" role="status">
        <Spinner size={12} /> Finding what you mean…
      </p>
    );
  }
  const count = change.targets.length;
  if (!count) {
    return (
      <p className="sift-wish" role="status">
        No mail matches that{change.search && `: ${change.search}`}.
      </p>
    );
  }
  const hidden = count - change.rows.length;
  return (
    <>
      <ul className="sift-wish-rows" aria-label="What will change">
        {change.rows.map((r) => (
          <li key={`${r.accountId}/${r.id}`}>
            <b>{senderOf(r.participants)}</b>
            <span>{decodeRfc2047(r.subject) || '(No subject)'}</span>
            <time className="num">{formatRowDate(r.lastMessageAt)}</time>
          </li>
        ))}
        {hidden > 0 && <li className="sift-wish-more">and {hidden} more</li>}
      </ul>
      {change.more && <p className="sift-wish">There are more. This is the newest {count}.</p>}
      <Cmdk.Item value="do-it" className="sift-palette-item sift-wish-do" onSelect={onDo}>
        <span>{describeSteps(change.steps, count)}</span>
        <Kbd>↵</Kbd>
      </Cmdk.Item>
    </>
  );
}
