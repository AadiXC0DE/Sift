import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import type { ActionKind, Address, GestureTarget } from '../../app/ipc/types';
import { formatInZone, timezoneName } from '../mail-utilities/time';
import { readSiftError } from '../../lib/siftError';
import { useLabels } from '../../stores/labelsStore';
import { useSettings } from '../../stores/settingsStore';
import { useUi } from '../../stores/uiStore';
import { useView } from '../../stores/viewStore';
import { registerUndo, undoGesture } from '../actions/dispatch';
import { isValidEmail } from '../compose/recipients';
import type { AiPlan, AiStep } from '../ai/ipc';

export type Change = Extract<AiPlan, { kind: 'act' }>;
export type Message = Extract<AiPlan, { kind: 'write' }>;

/** Before and after doing it. `x` is what it is done to. */
const WORDS: Record<AiStep['what'], (x: string, step: AiStep) => [string, string]> = {
  archive: (x) => [`Archive ${x}`, `Archived ${x}`],
  trash: (x) => [`Move ${x} to Trash`, `Moved ${x} to Trash`],
  spam: (x) => [`Mark ${x} as spam`, `Marked ${x} as spam`],
  markRead: (x) => [`Mark ${x} as read`, `Marked ${x} as read`],
  markUnread: (x) => [`Mark ${x} as unread`, `Marked ${x} as unread`],
  star: (x) => [`Star ${x}`, `Starred ${x}`],
  unstar: (x) => [`Unstar ${x}`, `Unstarred ${x}`],
  label: (x, s) => [`Add ${s.label} to ${x}`, `Added ${s.label} to ${x}`],
  snooze: (x, s) => {
    const until = s.until ? formatInZone(s.until, timezoneName()) : '';
    return [`Snooze ${x} until ${until}`, `Snoozed ${x} until ${until}`];
  },
};

/** “Add Invoices to 7 conversations and archive them”. */
export function describeChange(steps: AiStep[], count: number, done = false): string {
  const all = count === 1 ? 'the conversation' : `${count} conversations`;
  const parts = steps.map((step, i) => {
    const text = WORDS[step.what](i ? (count === 1 ? 'it' : 'them') : all, step)[done ? 1 : 0];
    return i ? text[0].toLowerCase() + text.slice(1) : text;
  });
  const last = parts.pop()!;
  return parts.length ? `${parts.join(', ')} and ${last}` : last;
}

const ACTIONS: Partial<Record<AiStep['what'], ActionKind>> = {
  archive: { kind: 'archive' },
  trash: { kind: 'trash' },
  spam: { kind: 'spam' },
  markRead: { kind: 'read', on: true },
  markUnread: { kind: 'read', on: false },
  star: { kind: 'star', on: true },
  unstar: { kind: 'star', on: false },
};

/** Do every step as one gesture, so one undo takes all of them back. */
export async function perform(change: Change): Promise<void> {
  const open = useView.getState().openThread;
  const targets: GestureTarget[] = change.open ? (open ? [open] : []) : change.targets;
  if (!targets.length) return;
  const gestureId = crypto.randomUUID();
  const act = (on: GestureTarget[], action: ActionKind) =>
    api.threads_action({ gestureId, targets: on, action });
  let began = false;
  try {
    for (const step of change.steps) {
      if (step.what === 'snooze') await api.snooze_set({ gestureId, targets, wakeAt: step.until! });
      else if (step.what === 'label') {
        // The same name is another label in each account.
        const labels = Object.values(useLabels.getState().labels);
        for (const accountId of new Set(targets.map((t) => t.accountId))) {
          const label = labels.find((l) => l.account_id === accountId && l.name === step.label);
          const there = targets.filter((t) => t.accountId === accountId);
          if (label) await act(there, { kind: 'addLabel', labelId: label.id });
        }
      } else await act(targets, ACTIONS[step.what]!);
      began = true;
    }
  } catch (e) {
    toast.error(readSiftError(e).message);
    // Nothing is left half done.
    if (began) await undoGesture(gestureId);
    return;
  }
  const label = describeChange(change.steps, targets.length, true);
  registerUndo(gestureId, label);
  toast(label, {
    action: { label: 'Undo (z)', onClick: () => void undoGesture(gestureId) },
    duration: useSettings.getState().settings.undoToastDuration * 1000 || 8000,
  });
}

/** Open the composer with the message being written. The user sends it. */
export async function write(message: Message, accountIds: string[]): Promise<void> {
  const open = useView.getState().openThread;
  const { setCompose } = useUi.getState();
  if (message.open && open) {
    return setCompose({ mode: 'reply', thread: open, write: message.say });
  }
  const person = message.to && (await findPerson(message.to, accountIds));
  setCompose({
    mode: 'new',
    prefill: {
      accountId: person ? person.accountId : undefined,
      to: person ? [person.address] : [],
      subject: message.subject,
    },
    write: message.say,
  });
  if (message.to && !person) toast(`No address found for “${message.to}”. Add it yourself.`);
}

async function findPerson(
  name: string,
  accountIds: string[],
): Promise<{ accountId?: string; address: string } | null> {
  if (isValidEmail(name)) return { address: name };
  const found = await Promise.all(
    accountIds.map(async (accountId) => {
      const [best] = await api.contacts_suggest(accountId, name, 1).catch(() => []);
      return best && { accountId, best };
    }),
  );
  // The account the user writes to this person from.
  const [first] = found.filter((f) => !!f).sort((a, b) => b.best.useCount - a.best.useCount);
  if (!first) return null;
  const { name: full, email } = first.best;
  return { accountId: first.accountId, address: full ? `"${full.replace(/"/g, '')}" <${email}>` : email };
}

export const senderOf = (people: Address[]): string => people[0]?.n || people[0]?.e || 'Unknown';
