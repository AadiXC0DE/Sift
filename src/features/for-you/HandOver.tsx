import { useState } from 'react';
import { readSiftError } from '../../lib/siftError';
import { useAccounts } from '../../stores/accountsStore';
import { useSettings } from '../../stores/settingsStore';
import { useUi } from '../../stores/uiStore';
import { Button } from '../../ui/Button';
import { Dialog } from '../../ui/Dialog';
import { Switch } from '../../ui/Switch';
import { aiName, useAi } from '../ai/aiStore';
import { ai, type AiStatus } from '../ai/ipc';
import { learnStyle } from './store';

/**
 * Asked once, right after an AI is connected: what may it do by itself? This
 * is the user's agreement, so it says what is read and where it goes.
 */
export function HandOver({ status }: { status: AiStatus }) {
  const name = aiName(status.provider!);
  const brief = useSettings((s) => s.settings.brief);
  const [wants, setWants] = useState({
    read: true,
    complete: true,
    followUps: true,
    style: true,
    brief: true,
  });
  const accounts = useAccounts((s) => s.accounts);
  const [excluded, setExcluded] = useState(status.excludedAccounts);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const jobs = [
    {
      id: 'read',
      title: 'Read new mail and have replies ready',
      text: 'Says what each person wants. Starts with your 25 newest unread.',
    },
    {
      id: 'complete',
      title: 'Finish my sentences',
      text: 'Offers the next words when you pause. Tab takes them.',
    },
    {
      id: 'followUps',
      title: 'Follow up for me',
      text: 'Writes a nudge when somebody hasn’t answered in three days.',
    },
    !status.style && {
      id: 'style',
      title: 'Sound like me',
      text: 'Reads some mail you sent, once, to learn your tone.',
    },
    brief === 'off' && {
      id: 'brief',
      title: 'Tell me in the morning what needs me',
      text: 'One notification on weekdays at eight.',
    },
  ].filter((job) => !!job) as { id: keyof typeof wants; title: string; text: string }[];

  const close = () => useUi.getState().setHandOver(false);
  const settle = async (yes: boolean) => {
    setBusy(true);
    try {
      if (yes && excluded.join() !== status.excludedAccounts.join()) {
        await ai.update({ excludedAccounts: excluded });
      }
      const next = await ai.update(
        yes
          ? {
              setUp: true,
              prepareInbox: wants.read,
              complete: wants.complete,
              followUps: wants.followUps,
            }
          : { setUp: true },
      );
      useAi.getState().apply(next);
      close();
      if (!yes) return;
      if (wants.brief && brief === 'off') void useSettings.getState().set({ brief: 'weekdays' });
      if (wants.style && !status.style) {
        void learnStyle(accounts.map((a) => a.id).filter((id) => !next.excludedAccounts.includes(id)));
      }
      if (wants.read || wants.followUps) useUi.getState().setUtility('for_you');
    } catch (e) {
      setError(readSiftError(e).message);
      setBusy(false);
    }
  };
  const local = status.provider === 'local' && status.onThisComputer;
  return (
    <Dialog open onClose={() => void settle(false)} title={`What should ${name} do for you?`} width={460}>
      <div className="sift-hand-over">
        {jobs.map(({ id, title, text }) => (
          <label key={id}>
            <span>
              {title}
              <small>{text}</small>
            </span>
            <Switch
              checked={wants[id]}
              ariaLabel={title}
              onChange={(on) => setWants((w) => ({ ...w, [id]: on }))}
            />
          </label>
        ))}
        {accounts.length > 1 && (
          <fieldset>
            <legend>With the mail of</legend>
            {accounts.map((a) => (
              <label key={a.id}>
                <input
                  type="checkbox"
                  checked={!excluded.includes(a.id)}
                  onChange={(e) =>
                    setExcluded((all) =>
                      e.target.checked ? all.filter((id) => id !== a.id) : [...all, a.id],
                    )
                  }
                />
                {a.email}
              </label>
            ))}
          </fieldset>
        )}
        <p>
          {local
            ? 'The mail this needs, and what you’re writing, go to the model on this computer. '
            : `The mail this needs, and what you’re writing, go from this computer to ${name}. `}
          At most {status.prepareLimit} messages are read a day, which you can change in Settings.{' '}
          <b>Nothing is sent, archived or deleted until you say yes.</b>
        </p>
        {error && <p role="alert">{error}</p>}
        <footer>
          <Button variant="ghost" disabled={busy} onClick={() => void settle(false)}>
            Not now
          </Button>
          <Button
            variant="primary"
            disabled={busy || !jobs.some((j) => wants[j.id]) || excluded.length === accounts.length}
            onClick={() => void settle(true)}
          >
            Start
          </Button>
        </footer>
      </div>
    </Dialog>
  );
}
