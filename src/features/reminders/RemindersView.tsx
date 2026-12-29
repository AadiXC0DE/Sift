import { useEffect, useState } from 'react';
import { Bell, CalendarClock, X } from 'lucide-react';
import { toast } from 'sonner';
import { useUi } from '../../stores/uiStore';
import { Button } from '../../ui/Button';
import { IconButton } from '../../ui/IconButton';
import { NamedFace, NothingHere } from '../../ui/Panel';
import { useReminders } from './remindersStore';
import { ReminderDialog } from './ReminderDialog';
import { byWhen, timeUnder } from '../mail-utilities/ahead';
import { utilities, type ReminderRow } from '../mail-utilities/ipc';
import { formatInZone, timezoneName } from '../mail-utilities/time';
import { readSiftError } from '../../lib/siftError';

/**
 * A due reminder whose notification never went out (P8.2).
 *
 * The backend marks delivery before it notifies, so `due` means exactly one
 * thing: the deadline passed and no delivery was confirmed — normally because
 * notifications are denied or Sift was not running. Saying so is the point:
 * the reminder is still visible instead of silently failing.
 */
const STATE_COPY: Record<ReminderRow['state'], string> = {
  scheduled: 'Scheduled',
  due: 'Due, but no notification was shown',
  delivered: 'Notified',
  completed: 'Done',
};

export function RemindersView({
  accountIds,
  onOpenThread,
}: {
  accountIds: string[];
  onOpenThread: (ref: { accountId: string; threadId: string }) => void;
}) {
  const rows = useReminders((s) => s.rows);
  const loaded = useReminders((s) => s.loaded);
  const error = useReminders((s) => s.error);
  const refresh = useReminders((s) => s.refresh);
  const [editing, setEditing] = useState<ReminderRow | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const zone = timezoneName();

  const key = accountIds.join(',');
  useEffect(() => {
    void refresh(key ? key.split(',') : []);
  }, [key, refresh]);

  const remove = async (row: ReminderRow) => {
    setBusy(`${row.accountId}:${row.threadId}`);
    try {
      await utilities.reminder_clear({
        targets: [{ accountId: row.accountId, threadId: row.threadId }],
      });
      toast('Reminder removed');
    } catch (e) {
      toast.error(readSiftError(e).message);
    } finally {
      setBusy(null);
      void refresh(key ? key.split(',') : []);
    }
  };

  return (
    <div className="sift-ai-view sift-panel">
      <header>
        <h2>Reminders</h2>
        {rows.length > 0 && <span className="num">{rows.length}</span>}
      </header>
      <div className="sift-panel-scroll">
        {!loaded && error && (
          <div role="alert" className="sift-panel-error">
            <span>Could not read reminders: {error}</span>
            <Button size="sm" onClick={() => void refresh(key ? key.split(',') : [])}>
              Retry
            </Button>
          </div>
        )}
        {loaded && rows.length === 0 && (
          <NothingHere
            icon={<Bell size={20} strokeWidth={1.6} />}
            line="No reminders"
            sub="“Remind me…” in the menu of a message brings it up again, and leaves it where it is."
          >
            <Button size="sm" onClick={() => useUi.getState().setUtility(null)}>
              Back to your mail
            </Button>
          </NothingHere>
        )}
        {byWhen(rows, (row) => row.remindAt).map((group) => (
          <section key={group.title} aria-label={group.title}>
            <h3>{group.title}</h3>
            <ul>
              {group.items.map((row) => {
                const id = `${row.accountId}:${row.threadId}`;
                const subject = row.subject || '(No subject)';
                return (
                  <li key={id} className="sift-panel-row" data-testid={`reminder-${id}`}>
                    <button className="sift-panel-main" onClick={() => onOpenThread(row)}>
                      <NamedFace who={row.fromName || '?'} />
                      <b>{row.fromName || subject}</b>
                      <time
                        className="sift-panel-side num"
                        dateTime={new Date(row.remindAt).toISOString()}
                        title={formatInZone(row.remindAt, zone)}
                      >
                        {timeUnder(row.remindAt)}
                      </time>
                      <span className="sift-panel-line">{row.fromName ? subject : ''}</span>
                      {row.state !== 'scheduled' && (
                        <span className="sift-panel-when" data-late={row.state === 'due' || undefined}>
                          <Bell size={13} aria-hidden />
                          <span>{STATE_COPY[row.state]}</span>
                        </span>
                      )}
                    </button>
                    <div className="sift-panel-over">
                      <IconButton
                        tip="Reschedule"
                        size="sm"
                        disabled={busy === id}
                        onClick={() => setEditing(row)}
                      >
                        <CalendarClock size={15} />
                      </IconButton>
                      <IconButton
                        tip="Remove"
                        size="sm"
                        disabled={busy === id}
                        onClick={() => void remove(row)}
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
      <ReminderDialog
        target={editing ? { accountId: editing.accountId, threadId: editing.threadId } : null}
        subject={editing?.subject ?? undefined}
        existing={editing}
        onClose={() => setEditing(null)}
        onSaved={() => void refresh(key ? key.split(',') : [])}
      />
    </div>
  );
}
