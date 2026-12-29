import { useEffect, useState } from 'react';
import { create } from 'zustand';
import { MailCheck, X } from 'lucide-react';
import { formatMessageDate } from '../../lib/dates';
import { useView } from '../../stores/viewStore';
import { Button } from '../../ui/Button';
import { IconButton } from '../../ui/IconButton';
import { NamedFace, NothingHere } from '../../ui/Panel';
import { Spinner } from '../../ui/Spinner';
import { dispatchAction } from '../actions/dispatch';
import { AiError } from './AiError';
import { useAiConnected } from './aiStore';
import { ConnectFirst } from './ConnectFirst';
import type { CatchUpItem } from './ipc';
import { useAiRun } from './useAiRun';

/** The last result, so opening a conversation full-width does not lose it. */
const useCatchUp = create<{ key: string; items: CatchUpItem[] | null }>(() => ({ key: '', items: null }));

const GROUPS: { needs: CatchUpItem['needs']; title: string }[] = [
  { needs: 'reply', title: 'Waiting for your reply' },
  { needs: 'action', title: 'To do' },
  { needs: 'followUp', title: 'No answer yet' },
  { needs: 'nothing', title: 'Good to know' },
];

/** Unread mail from people, one line each, most pressing first. */
export function CatchUpView({ accountIds, onClose }: { accountIds: string[]; onClose: () => void }) {
  const connected = useAiConnected();
  const key = accountIds.join();
  const saved = useCatchUp();
  const items = saved.key === key ? saved.items : null;
  const open = useView((s) => s.openThread?.threadId);
  const run = useAiRun();

  const refresh = async () => {
    useCatchUp.setState({ key, items: null });
    const output = await run.start({ kind: 'catchUp', accountIds });
    if (output) useCatchUp.setState({ key, items: output.items ?? [] });
  };
  // Opening the view asks for a catch-up. Connecting an AI behind it does not:
  // there may still be an account to exclude first.
  const [asked, setAsked] = useState(connected);
  useEffect(() => {
    if (asked && connected && !items) void refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [asked, connected, key]);

  const markRead = (done: CatchUpItem[]) => {
    for (const accountId of new Set(done.map((i) => i.accountId))) {
      const threadIds = done.filter((i) => i.accountId === accountId).map((i) => i.threadId);
      void dispatchAction({ accountId, threadIds, action: { kind: 'read', on: true } });
    }
    useCatchUp.setState({ key, items: (items ?? []).filter((i) => !done.includes(i)) });
  };

  return (
    <div className="sift-ai-view sift-panel">
      <header>
        <h2>Catch up</h2>
        {items && (
          <button className="sift-text-btn" onClick={() => void refresh()}>
            Refresh
          </button>
        )}
        <IconButton tip="Close" size="sm" onClick={onClose}>
          <X size={16} />
        </IconButton>
      </header>
      {!connected && <ConnectFirst to="get a short list of what needs you" />}
      {connected && !asked && (
        <div className="sift-ai-connect">
          <p>Ready when you are. Your unread mail from people will be read once, now.</p>
          <Button variant="primary" onClick={() => setAsked(true)}>
            Catch up
          </Button>
        </div>
      )}
      {run.state === 'running' && (
        <p className="sift-ai-wait" role="status">
          <Spinner size={12} /> Reading your unread mail…
        </p>
      )}
      {run.error && <AiError error={run.error} onRetry={() => void refresh()} />}
      {items?.length === 0 && (
        <NothingHere
          icon={<MailCheck size={20} strokeWidth={1.6} />}
          line="Nothing unread from people"
          sub="When somebody writes, a line about it is one click away."
        >
          <Button size="sm" onClick={onClose}>
            Back to your mail
          </Button>
        </NothingHere>
      )}
      {!!items?.length && (
        <div className="sift-panel-scroll">
          {GROUPS.map(({ needs, title }) => {
            const group = items.filter((i) => i.needs === needs);
            if (!group.length) return null;
            return (
              <section key={needs}>
                <h3>{title}</h3>
                <ul className="sift-ai-rows sift-catch-up">
                  {group.map((i) => (
                    <li key={`${i.accountId}/${i.threadId}`} className="sift-panel-row">
                      <button
                        className="sift-panel-main"
                        aria-current={open === i.threadId || undefined}
                        onClick={() =>
                          useView.getState().setOpenThread({ accountId: i.accountId, threadId: i.threadId })
                        }
                      >
                        <NamedFace who={i.from} />
                        <b>{i.from}</b>
                        <time className="sift-panel-side num">{formatMessageDate(i.at)}</time>
                        <small>{i.line}</small>
                      </button>
                    </li>
                  ))}
                </ul>
                {needs === 'nothing' && (
                  <div className="sift-panel-do">
                    <Button size="sm" onClick={() => markRead(group)}>
                      Mark {group.length === 1 ? 'it' : group.length} as read
                    </Button>
                  </div>
                )}
              </section>
            );
          })}
        </div>
      )}
    </div>
  );
}
