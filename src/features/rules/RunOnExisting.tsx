import { useEffect, useState } from 'react';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { readSiftError } from '../../lib/siftError';
import { Button } from '../../ui/Button';
import { Dialog } from '../../ui/Dialog';
import { utilities, type MailRule, type RulePreview } from '../mail-utilities/ipc';
import { storedInput } from './sentence';

/** What changes nothing but the present: none of it makes sense for old mail. */
const ONLY_NEW = ['snooze', 'remind', 'notify', 'draftReply'];

/** Use an exact rule on mail that came before it. How much that is comes first. */
export function RunOnExisting({ rule, onClose }: { rule: MailRule; onClose: () => void }) {
  const [preview, setPreview] = useState<RulePreview | null>(null);
  const [applied, setApplied] = useState<number | null>(null);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    utilities.rules_preview({ accountId: rule.accountId, rule: storedInput(rule) }).then(
      (found) => live && setPreview(found),
      (e) => live && setError(readSiftError(e).message),
    );
    return () => {
      live = false;
    };
  }, [rule]);

  const run = async () => {
    setRunning(true);
    try {
      const { accountId, id: ruleId, revision } = rule;
      const result = await utilities.rules_apply_existing({ accountId, ruleId, revision });
      setApplied(result.applied);
    } catch (e) {
      setError(readSiftError(e).message);
    }
    setRunning(false);
  };
  const count = preview?.count ?? 0;
  const messages = (n: number) => (n === 1 ? '1 message' : `${n} messages`);
  const useful = rule.actions.some((a) => !ONLY_NEW.includes(a.kind));
  return (
    <Dialog open onClose={onClose} title={`Run “${rule.name}” on mail that is here`} width={480}>
      <div className="sift-form sift-rule-run">
        {error ? (
          <p role="alert">{error}</p>
        ) : applied !== null ? (
          <p role="status">Done, for {messages(applied)}. It is in the list of what this rule did.</p>
        ) : !useful ? (
          <p>This rule only does things that make sense for new mail.</p>
        ) : !preview ? (
          <p role="status">Counting…</p>
        ) : count === 0 ? (
          <p>No mail that is here fits this rule.</p>
        ) : (
          <>
            <p role="status">It fits {messages(count)}, such as:</p>
            <ul>
              {preview.sample.slice(0, 3).map((m) => (
                <li key={m.messageId ?? m.threadId}>
                  <b>{m.fromName || m.fromEmail}</b> {decodeRfc2047(m.subject) || '(No subject)'}
                </li>
              ))}
            </ul>
            {rule.actions.some((a) => ONLY_NEW.includes(a.kind)) && (
              <p>Reminders, notifications, replies and snoozing are only for new mail.</p>
            )}
          </>
        )}
        <div>
          <span />
          <Button onClick={onClose}>{applied === null ? 'Cancel' : 'Close'}</Button>
          {applied === null && useful && count > 0 && (
            <Button variant="primary" disabled={running} onClick={() => void run()}>
              {running ? 'Working…' : `Run on ${messages(count)}`}
            </Button>
          )}
        </div>
      </div>
    </Dialog>
  );
}
