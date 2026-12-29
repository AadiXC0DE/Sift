import React from 'react';
import { AlertTriangle, Check, Clock, Loader, Send, X, type LucideIcon } from 'lucide-react';
import type { OutboxOp, OperationState } from '../../app/ipc/types';
import { useAccounts } from '../../stores/accountsStore';
import { useOutbox, OUTBOX_PAGE_LIMIT } from '../../stores/outboxStore';
import { formatRowDate } from '../../lib/dates';
import { Button } from '../../ui/Button';
import { EmptyState } from '../../ui/EmptyState';
import { IconButton } from '../../ui/IconButton';
import '../../styles/panels.css';

/**
 * The compact Outbox (P6.6).
 *
 * Every value this panel renders is a lightweight summary the backend composed
 * at enqueue time — recipient summary, locally known subject, action, schedule
 * or retry time and the error. The raw MIME payload never crosses this boundary
 * and never appears in the DOM; the panel has no field to put it in.
 */
export function OutboxPanel({ onClose }: { onClose?: () => void }) {
  const accounts = useAccounts((s) => s.accounts);
  const included = useAccounts((s) => s.included);
  const operations = useOutbox((s) => s.operations);
  const counts = useOutbox((s) => s.counts);
  const total = useOutbox((s) => s.total);
  const nextCursor = useOutbox((s) => s.nextCursor);
  const loading = useOutbox((s) => s.loading);
  const error = useOutbox((s) => s.error);
  const refresh = useOutbox((s) => s.refresh);
  const loadMore = useOutbox((s) => s.loadMore);

  const accountIds = React.useMemo(
    () => accounts.filter((a) => included[a.id] !== false).map((a) => a.id),
    [accounts, included],
  );
  const idsRef = React.useRef(accountIds);
  idsRef.current = accountIds;
  // The effect keys off the account *set*, not the array identity: a store that
  // hands back a fresh array each read must not restart the fetch forever.
  const accountKey = accountIds.join('|');

  React.useEffect(() => {
    void refresh(idsRef.current);
  }, [accountKey, refresh]);

  const needsYou = counts.failed + counts.uncertain;
  const head =
    counts.pending + counts.inflight === 0
      ? needsYou > 0
        ? `${needsYou} need${needsYou === 1 ? 's' : ''} attention`
        : 'Nothing is waiting'
      : `${counts.pending + counts.inflight} waiting`;

  return (
    <div role="region" aria-label="Outbox" data-testid="outbox-panel" className="sift-outbox">
      <header>
        <strong>Outbox</strong>
        <span>{head}</span>
        {onClose && (
          <IconButton tip="Close outbox" size="sm" onClick={onClose}>
            <X size={15} />
          </IconButton>
        )}
      </header>

      {error && (
        <div role="alert" className="sift-panel-error">
          <span>{error}</span>
        </div>
      )}

      <div role="list" className="sift-outbox-rows">
        {operations.length === 0 && !loading && (
          <EmptyState
            icon={<Send size={20} strokeWidth={1.6} />}
            line="Nothing is queued"
            sub="Mail you send waits here until the provider has accepted it."
          />
        )}
        {operations.map((op) => (
          <OutboxRow key={op.opId} op={op} />
        ))}
      </div>

      {(operations.length > 0 || counts.done > 0) && (
        <footer>
          {/* The count is the honest size of the queue; the list stays one page. */}
          {operations.length > 0 && (
            <span>{`Showing ${operations.length} of ${total.toLocaleString()}`}</span>
          )}
          {counts.done > 0 && <span>{counts.done.toLocaleString()} completed</span>}
          {nextCursor && (
            <Button
              size="sm"
              variant="ghost"
              onClick={() => void loadMore(idsRef.current)}
              disabled={loading}
            >
              {loading ? 'Loading…' : `Load ${OUTBOX_PAGE_LIMIT} more`}
            </Button>
          )}
        </footer>
      )}
    </div>
  );
}

const STATE_LABEL: Record<OperationState, string> = {
  pending: 'Queued',
  inflight: 'Sending',
  uncertain: 'Unconfirmed',
  done: 'Sent',
  failed: 'Failed',
  cancelled: 'Cancelled',
};

function stateLabel(op: OutboxOp): string {
  if (op.kind !== 'send' && op.state === 'inflight') return 'Syncing';
  if (op.kind !== 'send' && op.state === 'done') return 'Completed';
  return STATE_LABEL[op.state];
}

const STATE_ICON: Record<OperationState, LucideIcon> = {
  pending: Clock,
  inflight: Loader,
  uncertain: AlertTriangle,
  done: Check,
  failed: AlertTriangle,
  cancelled: X,
};

/**
 * When the operation will happen, stated from what is actually known: a
 * scheduled send has a time, a retry has the next attempt, and anything else is
 * described by its state rather than by an invented estimate.
 */
function whenText(op: OutboxOp, now: number): string {
  if (op.scheduledAt && op.scheduledAt > now) return `Scheduled for ${formatRowDate(op.scheduledAt, now)}`;
  if (op.retryAt && op.retryAt > now) return `Retries ${formatRowDate(op.retryAt, now)}`;
  if (op.state === 'inflight') return op.kind === 'send' ? 'Sending now' : 'Syncing with Gmail';
  if (op.state === 'uncertain') return 'Checking the provider for a sent copy';
  if (op.state === 'failed') return 'Needs retry';
  if (op.state === 'pending') return op.kind === 'send' ? 'Waiting to send' : 'Waiting to sync';
  return stateLabel(op);
}

function OutboxRow({ op }: { op: OutboxOp }) {
  const acknowledged = useOutbox((s) => s.acknowledged[op.opId] === true);
  const setAcknowledged = useOutbox((s) => s.setAcknowledged);
  const retry = useOutbox((s) => s.retry);
  const now = Date.now();
  const scheduled = op.state === 'pending' && !!op.scheduledAt && op.scheduledAt > now;
  const retryable = op.state === 'failed' || op.state === 'uncertain';
  // An uncertain send may already be in the provider's queue. Retrying is the
  // user's decision, made with the risk stated in plain words (P6.6); the
  // button refuses until that sentence is acknowledged.
  const needsAck = op.state === 'uncertain';

  const Icon = STATE_ICON[op.state];
  const named = op.recipientSummary || op.subject;

  return (
    <div
      role="listitem"
      data-testid={`outbox-row-${op.opId}`}
      data-state={op.state}
      className="sift-panel-row"
    >
      <div className="sift-panel-main">
        <span className="sift-outbox-mark" aria-hidden>
          <Icon size={15} strokeWidth={1.7} />
        </span>
        <b>{named || op.action}</b>
        <span className="sift-panel-side" data-testid={`outbox-state-${op.opId}`}>
          {scheduled ? 'Scheduled' : stateLabel(op)}
        </span>
        {op.recipientSummary && op.subject && <span className="sift-panel-line">{op.subject}</span>}
        <small>{[named && op.action, whenText(op, now)].filter(Boolean).join(' · ')}</small>
        {op.errorMessage && (
          <small role={op.state === 'failed' ? 'note' : undefined}>{op.errorMessage}</small>
        )}
      </div>
      {retryable && (
        <div className="sift-panel-do">
          {needsAck && (
            <label>
              <input
                type="checkbox"
                checked={acknowledged}
                onChange={(e) => setAcknowledged(op.opId, e.target.checked)}
                data-testid={`outbox-ack-${op.opId}`}
              />
              Send again (may arrive twice)
            </label>
          )}
          <Button
            size="sm"
            data-testid={`outbox-retry-${op.opId}`}
            disabled={needsAck && !acknowledged}
            onClick={() => void retry(op.opId, needsAck)}
          >
            <Send size={12} /> Retry
          </Button>
        </div>
      )}
    </div>
  );
}
