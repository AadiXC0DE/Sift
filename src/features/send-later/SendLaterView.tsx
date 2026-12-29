import { useEffect, useState } from 'react';
import { CalendarClock, Clock, PencilLine, X } from 'lucide-react';
import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import type { Draft, OutboxOp } from '../../app/ipc/types';
import { useUi } from '../../stores/uiStore';
import { Button } from '../../ui/Button';
import { IconButton } from '../../ui/IconButton';
import { NamedFace, NothingHere } from '../../ui/Panel';
import { Skeleton } from '../../ui/Skeleton';
import { readSiftError } from '../../lib/siftError';
import { byWhen, timeUnder } from '../mail-utilities/ahead';
import { utilities } from '../mail-utilities/ipc';
import { SEND_LATER_COPY, formatInZone, localWallTime, timezoneName } from '../mail-utilities/time';
import { useScheduled, type OutboxOpScheduled } from './scheduledStore';
import { ScheduleDialog, scheduleRequest, type ScheduleChoice } from './ScheduleDialog';

/**
 * The Send Later view (P8.1): one row per queued send that has a deadline.
 *
 * Every action here goes through the outbox: moving a deadline is
 * `send_reschedule`, sending immediately is `send_now`, and backing out is
 * `send_cancel`. Editing opens the message in the composer, which keeps it
 * scheduled. The view never claims a message is unsent because a local future was
 * dropped — it re-reads the rows it just changed.
 */
export function SendLaterView({
  accountIds,
  onEditDraft,
}: {
  accountIds: string[];
  onEditDraft: (draft: Draft) => void;
}) {
  const items = useScheduled((s) => s.items);
  const loading = useScheduled((s) => s.loading);
  const loaded = useScheduled((s) => s.loaded);
  const error = useScheduled((s) => s.error);
  const refresh = useScheduled((s) => s.refresh);
  const [editing, setEditing] = useState<OutboxOp | null>(null);
  const [busy, setBusy] = useState<number | null>(null);

  const key = accountIds.join(',');
  useEffect(() => {
    void refresh(key ? key.split(',') : []);
  }, [key, refresh]);

  const reschedule = async (op: OutboxOp, choice: ScheduleChoice) => {
    setEditing(null);
    setBusy(op.opId);
    try {
      await utilities.send_reschedule({ opId: op.opId, request: scheduleRequest(choice) });
      toast(`Scheduled for ${formatInZone(choice.notBefore, choice.timezone)}`);
    } catch (e) {
      // A send past its claim boundary cannot be moved; the honest report is
      // the backend's, and the row is re-read rather than left as it looked.
      toast.error(readSiftError(e).message);
    } finally {
      setBusy(null);
      void refresh(key ? key.split(',') : []);
    }
  };

  const act = async (op: OutboxOp, what: 'send-now' | 'cancel' | 'edit-draft') => {
    setBusy(op.opId);
    try {
      if (what === 'send-now') {
        await utilities.send_now({ opId: op.opId });
        toast('Sending now');
      } else if (what === 'edit-draft') {
        // It stays scheduled: the composer says so, and keeps the time.
        if (op.draftId) onEditDraft(await api.drafts_get({ localId: op.draftId }));
      } else {
        await api.send_cancel({ opId: op.opId });
        toast('Cancelled. The message is still in Drafts.');
      }
    } catch (e) {
      toast.error(readSiftError(e).message);
    } finally {
      setBusy(null);
      void refresh(key ? key.split(',') : []);
    }
  };

  const here = timezoneName();
  return (
    <div className="sift-ai-view sift-panel">
      <header>
        <h2>Send Later</h2>
        {items.length > 0 && <span className="num">{items.length}</span>}
      </header>
      <p className="sift-panel-note">{SEND_LATER_COPY}</p>
      <div className="sift-panel-scroll">
        {loading && !loaded && (
          <div className="sift-panel-waiting">
            <Skeleton h={56} />
          </div>
        )}
        {error && !loaded && (
          <div role="alert" className="sift-panel-error">
            <span>Could not read the outbox: {error}</span>
            <Button size="sm" onClick={() => void refresh(key ? key.split(',') : [])}>
              Retry
            </Button>
          </div>
        )}
        {loaded && items.length === 0 && (
          <NothingHere
            icon={<CalendarClock size={20} strokeWidth={1.6} />}
            line="Nothing scheduled"
            sub="Messages you schedule appear here until they send."
          >
            <Button size="sm" onClick={() => useUi.getState().setCompose({ mode: 'new' })}>
              Write a message
            </Button>
          </NothingHere>
        )}
        {byWhen(items, (op) => op.scheduledAt ?? 0).map((group) => (
          <section key={group.title} aria-label={group.title}>
            <h3>{group.title}</h3>
            <ul>
              {group.items.map((op) => {
                const sched = op as OutboxOp & OutboxOpScheduled;
                const zone = sched.scheduledTimezone || here;
                const when = op.scheduledAt ?? 0;
                const pending = op.state === 'pending';
                const to = op.recipientSummary ?? '';
                return (
                  <li key={op.opId} className="sift-panel-row" data-testid={`scheduled-${op.opId}`}>
                    <div className="sift-panel-main">
                      {/* “Anna Weber +2”: the picture is of the first. */}
                      <NamedFace who={to.replace(/ \+\d+$|,.*$/, '') || '?'} />
                      <b data-none={!to || undefined}>{to || 'Nobody yet'}</b>
                      <span className="sift-panel-line">{op.subject || '(No subject)'}</span>
                      <span
                        className="sift-panel-when"
                        data-late={!pending || undefined}
                        title={`${formatInZone(when, zone)} · ${zone}`}
                      >
                        <Clock size={13} aria-hidden />
                        <span>
                          {op.state === 'inflight'
                            ? `Sending now · was scheduled for ${formatInZone(when, zone)}`
                            : `Sends ${zone === here ? timeUnder(when) : formatInZone(when, zone)} · ${zone.replace(/_/g, ' ')}`}
                        </span>
                      </span>
                    </div>
                    <div className="sift-panel-do">
                      <Button
                        size="sm"
                        disabled={sched.canSendNow === false || busy === op.opId}
                        onClick={() => void act(op, 'send-now')}
                      >
                        Send now
                      </Button>
                      <IconButton
                        tip="Edit draft"
                        size="sm"
                        disabled={!pending || busy === op.opId}
                        onClick={() => void act(op, 'edit-draft')}
                      >
                        <PencilLine size={15} />
                      </IconButton>
                      <IconButton
                        tip="Edit time"
                        size="sm"
                        disabled={!pending || busy === op.opId}
                        onClick={() => setEditing(op)}
                        data-testid={`scheduled-edit-time-${op.opId}`}
                      >
                        <CalendarClock size={15} />
                      </IconButton>
                      <IconButton
                        tip="Cancel send"
                        size="sm"
                        disabled={busy === op.opId}
                        onClick={() => void act(op, 'cancel')}
                      >
                        <X size={16} />
                      </IconButton>
                    </div>
                  </li>
                );
              })}
            </ul>
          </section>
        ))}
      </div>
      {editing && (
        <ScheduleDialog
          open
          title="Change send time"
          submitLabel="Move send"
          initialLocal={
            (editing as OutboxOp & OutboxOpScheduled).scheduledLocalTime ??
            localWallTime(new Date(editing.scheduledAt ?? Date.now()))
          }
          onClose={() => setEditing(null)}
          onConfirm={(choice) => void reschedule(editing, choice)}
        />
      )}
    </div>
  );
}
