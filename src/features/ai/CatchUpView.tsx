import { useEffect, useState } from 'react';
import { create } from 'zustand';
import { X } from 'lucide-react';
import { formatMessageDate } from '../../lib/dates';
import { useView } from '../../stores/viewStore';
import { Button } from '../../ui/Button';
import { EmptyState } from '../../ui/EmptyState';
import { IconButton } from '../../ui/IconButton';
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
    <div className="sift-ai-view">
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
      {items?.length === 0 && <EmptyState line="Nothing unread from people" />}
      {!!items?.length && (
        <div className="sift-ai-scroll">
          {GROUPS.map(({ needs, title }) => {
            const group = items.filter((i) => i.needs === needs);
            if (!group.length) return null;
            return (
              <section key={needs}>
                <h3>{title}</h3>
                <ul className="sift-ai-rows">
                  {group.map((i) => (
                    <li key={`${i.accountId}/${i.threadId}`}>
                      <button
                        aria-current={open === i.threadId || undefined}
                        onClick={() =>
                          useView.getState().setOpenThread({ accountId: i.accountId, threadId: i.threadId })
                        }
                      >
                        <b>{i.from}</b>
                        <time className="num">{formatMessageDate(i.at)}</time>
                        <small>{i.line}</small>
                      </button>
                    </li>
                  ))}
                </ul>
                {needs === 'nothing' && (
                  <Button size="sm" onClick={() => markRead(group)}>
                    Mark {group.length === 1 ? 'it' : group.length} as read
                  </Button>
                )}
              </section>
            );
          })}
        </div>
      )}
    </div>
  );
}
