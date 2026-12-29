import { useMemo } from 'react';
import { FileText, Paperclip, PencilLine } from 'lucide-react';
import type { Address, Draft } from '../../app/ipc/types';
import { useAccounts } from '../../stores/accountsStore';
import { useUi } from '../../stores/uiStore';
import { formatAddressList } from '../compose/recipients';
import { htmlToPlainText } from '../compose/plainText';
import { relativeTime } from '../../lib/dates';
import { Avatar } from '../../ui/Avatar';
import { Button } from '../../ui/Button';
import { NothingHere } from '../../ui/Panel';
import { Spinner } from '../../ui/Spinner';
import { Chip } from '../../ui/Chip';
import { dateHeadings } from '../thread-list/dateGroups';
import { useDrafts } from './useDrafts';

// Only non-`editing` states carry a chip; `editing` is the default and says
// nothing, unless the message was scheduled and an edit of it was never
// finished. Unknown states fall back to their raw name rather than vanishing.
const STATE_LABEL: Record<string, string> = {
  queued: 'Queued',
  sent: 'Sent',
  failed: 'Failed',
};
const STATE_COLOR: Record<string, string> = {
  queued: 'var(--warning)',
  sent: 'var(--success)',
  failed: 'var(--danger)',
};

const nameOf = (a: Address): string => a.n || a.e;

/**
 * Recipient summary. `To` leads when present; otherwise the first non-empty
 * of Cc/Bcc names the audience so a draft with only a copy list is not blank.
 * More than three addresses in total add a `+N more` count.
 */
function recipientLine(draft: Draft): { people: Address[]; field: string; more: number } {
  const { toJson, ccJson, bccJson } = draft;
  const total = toJson.length + ccJson.length + bccJson.length;
  const more = total > 3 ? total - 3 : 0;
  if (toJson.length) return { people: toJson, field: '', more };
  if (ccJson.length) return { people: ccJson, field: 'Cc: ', more };
  return { people: bccJson, field: 'Bcc: ', more };
}

function DraftRow({
  draft,
  accountEmail,
  onOpen,
}: {
  draft: Draft;
  /** The address it is sent from, when there are several. */
  accountEmail?: string;
  onOpen: (d: Draft) => void;
}) {
  const subject = draft.subject.trim() || '(No subject)';
  const recipients = recipientLine(draft);
  // Body preview: markup flattened, whitespace collapsed, capped for one line.
  const snippet = htmlToPlainText(draft.bodyHtml.replace(/<(br|\/p|\/div|\/li)/gi, ' $&'))
    .replace(/\s+/g, ' ')
    .trim()
    .slice(0, 140);
  const attachments = draft.attachmentsJson.length;
  const scheduled = draft.scheduledAt != null;
  const chipLabel =
    draft.state === 'editing'
      ? scheduled && 'No longer scheduled'
      : scheduled && draft.state === 'queued'
        ? 'Scheduled'
        : (STATE_LABEL[draft.state] ?? draft.state);
  const chipColor = STATE_COLOR[draft.state] ?? (scheduled ? 'var(--warning)' : 'var(--accent)');

  const [first] = recipients.people;
  return (
    <li className="sift-panel-row">
      <button
        type="button"
        className="sift-panel-main"
        data-testid="draft-row"
        aria-label={`Open draft: ${subject}`}
        onClick={() => onOpen(draft)}
      >
        {first ? (
          <Avatar email={first.e} name={first.n} size={28} />
        ) : (
          <span className="sift-draft-nobody" aria-hidden>
            <PencilLine size={14} />
          </span>
        )}
        <b data-none={!first || undefined} title={formatAddressList(recipients.people)}>
          {first ? `${recipients.field}${recipients.people.map(nameOf).join(', ')}` : 'No recipients yet'}
        </b>
        <span className="sift-panel-side num">
          {recipients.more > 0 && <span>{`+${recipients.more} more`}</span>}
          {attachments > 0 && (
            <span role="img" aria-label={`${attachments} attachments`}>
              <Paperclip size={12} />
              {attachments}
            </span>
          )}
          {chipLabel && <Chip label={chipLabel} color={chipColor} />}
          {typeof draft.updatedAt === 'number' && draft.updatedAt > 0 && (
            <time>{relativeTime(draft.updatedAt)}</time>
          )}
        </span>
        <span className="sift-panel-line">
          <span>{subject}</span>
          {snippet && <small>{snippet}</small>}
        </span>
        {accountEmail && <small className="sift-panel-line">{accountEmail}</small>}
      </button>
    </li>
  );
}

export function DraftsList({
  accountIds,
  onOpenDraft,
}: {
  accountIds: string[];
  onOpenDraft: (d: Draft) => void;
}) {
  const { rows, nextCursor, initialLoading, loadingMore, error, loadMore, reload } = useDrafts(accountIds);

  const accounts = useAccounts((s) => s.accounts);
  const emailByAccount = useMemo(() => {
    const map = new Map<string, string>();
    for (const a of accounts) map.set(a.id, a.email);
    return map;
  }, [accounts]);

  const several = accountIds.length > 1;
  const days = useMemo(
    () => dateHeadings(rows.map((d) => ({ lastMessageAt: d.updatedAt || Date.now() }))),
    [rows],
  );
  const starts = [...days.keys()];

  const body = initialLoading ? (
    <div className="sift-panel-waiting">
      <Spinner />
      Loading drafts
    </div>
  ) : rows.length === 0 ? (
    error ? null : (
      <NothingHere
        icon={<FileText size={20} strokeWidth={1.6} />}
        line="No drafts"
        sub="What you write is kept here until you send it."
      >
        <Button size="sm" onClick={() => useUi.getState().setCompose({ mode: 'new' })}>
          Write a message
        </Button>
      </NothingHere>
    )
  ) : (
    <>
      {starts.map((start, i) => (
        <section key={start} aria-label={days.get(start)}>
          <h3>{days.get(start)}</h3>
          <ul>
            {rows.slice(start, starts[i + 1]).map((draft) => (
              <DraftRow
                key={`${draft.accountId}:${draft.localId}`}
                draft={draft}
                accountEmail={
                  several
                    ? draft.fromEmail || emailByAccount.get(draft.accountId) || draft.accountId
                    : undefined
                }
                onOpen={onOpenDraft}
              />
            ))}
          </ul>
        </section>
      ))}
      {nextCursor && (
        <div className="sift-panel-more">
          <Button size="sm" onClick={loadMore} disabled={loadingMore}>
            {loadingMore ? 'Loading…' : 'Load more'}
          </Button>
        </div>
      )}
    </>
  );

  return (
    <div className="sift-panel-scroll" style={{ height: '100%' }}>
      {error && (
        <div role="alert" className="sift-panel-error">
          <span>{error}</span>
          <Button size="sm" onClick={reload}>
            Retry
          </Button>
        </div>
      )}
      {body}
    </div>
  );
}
