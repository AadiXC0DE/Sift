/** Several changes to the same conversations as one, with one undo. */
import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import type { ActionKind, GestureTarget } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { useAccounts } from '../../stores/accountsStore';
import { useSettings } from '../../stores/settingsStore';
import { formatInZone, timezoneName } from '../mail-utilities/time';
import { registerUndo, undoGesture } from './dispatch';

/** Nothing here sends, deletes for good or opens anything, and nothing may. */
export type StepKind =
  | 'archive'
  | 'trash'
  | 'spam'
  | 'markRead'
  | 'markUnread'
  | 'star'
  | 'unstar'
  | 'label'
  | 'unlabel'
  | 'snooze';

export interface Step {
  what: StepKind;
  /** The name of a label: the same name has another id in each account. */
  label: string;
  /** When a snooze ends. */
  until: number | null;
}

/** Before and after doing it. `x` is what it is done to. */
const WORDS: Record<StepKind, (x: string, step: Step) => [string, string]> = {
  archive: (x) => [`Archive ${x}`, `Archived ${x}`],
  trash: (x) => [`Move ${x} to Trash`, `Moved ${x} to Trash`],
  spam: (x) => [`Mark ${x} as spam`, `Marked ${x} as spam`],
  markRead: (x) => [`Mark ${x} as read`, `Marked ${x} as read`],
  markUnread: (x) => [`Mark ${x} as unread`, `Marked ${x} as unread`],
  star: (x) => [`Star ${x}`, `Starred ${x}`],
  unstar: (x) => [`Unstar ${x}`, `Unstarred ${x}`],
  label: (x, s) => [`Add ${s.label} to ${x}`, `Added ${s.label} to ${x}`],
  unlabel: (x, s) => [`Remove ${s.label} from ${x}`, `Removed ${s.label} from ${x}`],
  snooze: (x, s) => {
    const until = s.until ? formatInZone(s.until, timezoneName()) : '';
    return [`Snooze ${x} until ${until}`, `Snoozed ${x} until ${until}`];
  },
};

/** “Add Invoices to 7 conversations and archive them”. */
export function describeSteps(steps: Step[], count: number, done = false): string {
  const all = count === 1 ? 'the conversation' : `${count} conversations`;
  const parts = steps.map((step, i) => {
    const text = WORDS[step.what](i ? (count === 1 ? 'it' : 'them') : all, step)[done ? 1 : 0];
    return i ? text[0].toLowerCase() + text.slice(1) : text;
  });
  const last = parts.pop()!;
  return parts.length ? `${parts.join(', ')} and ${last}` : last;
}

const ACTIONS: Partial<Record<StepKind, ActionKind>> = {
  archive: { kind: 'archive' },
  trash: { kind: 'trash' },
  spam: { kind: 'spam' },
  markRead: { kind: 'read', on: true },
  markUnread: { kind: 'read', on: false },
  star: { kind: 'star', on: true },
  unstar: { kind: 'star', on: false },
};

/** Do every step as one gesture, so one undo takes all of them back. False when nothing was changed. */
export async function performSteps(steps: Step[], targets: GestureTarget[]): Promise<boolean> {
  if (!targets.length || !steps.length) return false;
  const gestureId = crypto.randomUUID();
  const failed: string[] = [];
  const act = async (on: GestureTarget[], action: ActionKind) => {
    const { failures } = await api.threads_action({ gestureId, targets: on, action });
    failed.push(...(failures ?? []).map((f) => f.message));
  };
  const { wakeSnoozedUnread: wakeUnread, undoToastDuration } = useSettings.getState().settings;
  let began = false;
  try {
    const labelId = await labelsFor(steps, targets);
    for (const step of steps) {
      if (step.what === 'snooze') {
        await api.snooze_set({ gestureId, targets, wakeAt: step.until!, wakeUnread });
      } else if (step.what === 'label' || step.what === 'unlabel') {
        const kind = step.what === 'label' ? 'addLabel' : 'removeLabel';
        for (const accountId of new Set(targets.map((t) => t.accountId))) {
          await act(
            targets.filter((t) => t.accountId === accountId),
            { kind, labelId: labelId(accountId, step.label) },
          );
        }
      } else await act(targets, ACTIONS[step.what]!);
      began = true;
      if (failed.length) throw { code: 'db', message: failed[0], retryable: false };
    }
  } catch (e) {
    toast.error(readSiftError(e).message);
    // Nothing is left half done.
    if (began) await undoGesture(gestureId);
    return false;
  }
  const label = describeSteps(steps, targets.length, true);
  registerUndo(gestureId, label);
  toast(label, {
    action: { label: 'Undo (z)', onClick: () => void undoGesture(gestureId) },
    duration: undoToastDuration * 1000 || 8000,
  });
  return true;
}

/**
 * The ids of the labels in each account. Looked up before anything changes, so
 * nothing is archived without its label.
 */
async function labelsFor(
  steps: Step[],
  targets: GestureTarget[],
): Promise<(accountId: string, name: string) => string> {
  const ids = new Map<string, string>();
  const names = steps.filter((s) => s.what === 'label' || s.what === 'unlabel').map((s) => s.label);
  const key = (accountId: string, name: string) => `${accountId}/${name.toLowerCase()}`;
  if (names.length) {
    for (const accountId of new Set(targets.map((t) => t.accountId))) {
      const labels = await api.labels_list(accountId);
      for (const name of names) {
        const label = labels.find((l) => l.kind === 'user' && l.name.toLowerCase() === name.toLowerCase());
        if (!label) {
          const email = useAccounts.getState().accounts.find((a) => a.id === accountId)?.email;
          throw {
            code: 'no_label',
            message: `Nothing was changed: ${email} has no label “${name}”. Make it there first.`,
            retryable: false,
          };
        }
        ids.set(key(accountId, name), label.id);
      }
    }
  }
  return (accountId, name) => ids.get(key(accountId, name))!;
}
