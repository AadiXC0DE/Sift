import { Paperclip } from 'lucide-react';
import type { OnTheWay } from '../../app/ipc/types';
import { Avatar } from '../../ui/Avatar';
import { useAccounts } from '../../stores/accountsStore';
import { senderOf } from '../addresses/senders';
import { MailFrame } from '../thread-view/MailFrame';
import { readerId, undoSend, useOnTheWay } from './onTheWay';
import { stateWord } from './OnTheWayRows';

/** A message the user has just sent, as it stands in a conversation. */
export function OnTheWayMessage({ row }: { row: OnTheWay }) {
  const accounts = useAccounts((s) => s.accounts);
  const main = accounts.find((a) => a.id === row.accountId);
  const from = main && senderOf(accounts, main.id, row.fromEmail || main.email);
  const email = from?.email ?? row.fromEmail ?? '';
  return (
    <div className="sift-message" data-open data-testid={`sent-${row.localId}`}>
      <div className="sift-message-top">
        <div className="sift-message-head">
          <Avatar email={email || '?'} name={from?.name} size={32} />
          <span className="sift-message-from">
            <span>{from?.name || email}</span>
          </span>
          {row.state === 'waiting' && (
            <button className="sift-text-btn" onClick={() => void undoSend(row.opId)}>
              Undo
            </button>
          )}
          <span className="sift-row-date" aria-live="polite">
            {stateWord(row)}
          </span>
        </div>
      </div>
      <div className="sift-message-body">
        <p className="sift-sent-to">to {[...row.to, ...row.cc].map((a) => a.e).join(', ')}</p>
        {row.files.length > 0 && (
          <p className="sift-sent-to">
            <Paperclip size={13} aria-hidden /> {row.files.join(', ')}
          </p>
        )}
        <MailFrame messageId={readerId(row.localId)} html={row.bodyHtml} allowed darkSafe />
      </div>
    </div>
  );
}

/** The reader for one that is in no conversation yet. */
export function OnTheWayReader({ threadId }: { threadId: string }) {
  const row = useOnTheWay((s) => s.rows.find((r) => readerId(r.localId) === threadId));
  if (!row) return <div style={{ flex: 1 }} />;
  return (
    <div style={{ display: 'flex', flex: 1, flexDirection: 'column', minWidth: 0, minHeight: 0 }}>
      <header className="sift-reader-head">
        <div>
          <h1>{row.subject || '(No subject)'}</h1>
        </div>
      </header>
      <div className="sift-reader-body">
        <OnTheWayMessage row={row} />
      </div>
    </div>
  );
}
