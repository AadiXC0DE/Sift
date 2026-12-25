import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import type { ActionKind, Address, Contact, GestureTarget } from '../../app/ipc/types';
import { formatInZone, timezoneName } from '../mail-utilities/time';
import { readSiftError } from '../../lib/siftError';
import { useAccounts } from '../../stores/accountsStore';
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
  const failed: string[] = [];
  const act = async (on: GestureTarget[], action: ActionKind) => {
    const { failures } = await api.threads_action({ gestureId, targets: on, action });
    failed.push(...(failures ?? []).map((f) => f.message));
  };
  let began = false;
  try {
    const labels = await labelsFor(change.steps, targets);
    for (const step of change.steps) {
      if (step.what === 'snooze') await api.snooze_set({ gestureId, targets, wakeAt: step.until! });
      else if (step.what === 'label') {
        for (const [accountId, labelId] of labels) {
          await act(
            targets.filter((t) => t.accountId === accountId),
            { kind: 'addLabel', labelId },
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
    return;
  }
  const label = describeChange(change.steps, targets.length, true);
  registerUndo(gestureId, label);
  toast(label, {
    action: { label: 'Undo (z)', onClick: () => void undoGesture(gestureId) },
    duration: useSettings.getState().settings.undoToastDuration * 1000 || 8000,
  });
}

/**
 * The label of a step in each account: the same name is another label there.
 * Checked before anything changes, so nothing is archived without its label.
 */
async function labelsFor(steps: AiStep[], targets: GestureTarget[]): Promise<Map<string, string>> {
  const found = new Map<string, string>();
  const name = steps.find((s) => s.what === 'label')?.label;
  if (!name) return found;
  for (const accountId of new Set(targets.map((t) => t.accountId))) {
    const labels = await api.labels_list(accountId);
    const label = labels.find((l) => l.kind === 'user' && l.name.toLowerCase() === name.toLowerCase());
    if (!label) {
      const email = useAccounts.getState().accounts.find((a) => a.id === accountId)?.email;
      throw {
        code: 'no_label',
        message: `Nothing was changed: ${email} has no label “${name}”. Make it there first.`,
        retryable: false,
      };
    }
    found.set(accountId, label.id);
  }
  return found;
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
  if (message.to && !person) toast(`Who is “${message.to}”? Choose the address yourself.`);
}

/** What people are called: “ann” is Ann Lee and ann@…, but not Joanna. */
export function pickPerson<T extends Contact>(name: string, contacts: T[]): T | null {
  const wanted = words(name);
  const said = (c: Contact) => {
    const all = [...words(c.name ?? ''), ...words(c.email.split('@')[0])];
    return wanted.length > 0 && wanted.every((w) => all.includes(w));
  };
  const matching = contacts.filter(said).sort((a, b) => b.useCount - a.useCount);
  const distinct = (of: (c: T) => string) => new Set(matching.map((c) => of(c).trim().toLowerCase())).size;
  if (distinct((c) => c.email) === 1) return matching[0];
  // Several addresses of one person are fine when the user writes to one of
  // them. Anybody can write to the user under a name that is known.
  return distinct((c) => c.name || c.email) === 1 && matching[0].useCount > 0 ? matching[0] : null;
}

const words = (text: string): string[] =>
  text
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter(Boolean);

async function findPerson(
  name: string,
  accountIds: string[],
): Promise<{ accountId?: string; address: string } | null> {
  if (isValidEmail(name)) return { address: name };
  const found = await Promise.all(
    accountIds.map(async (accountId) => {
      const contacts = await api.contacts_suggest(accountId, name, 20).catch(() => []);
      return contacts.map((c) => ({ ...c, accountId }));
    }),
  );
  // The account the user writes to this person from most.
  const person = pickPerson(name, found.flat());
  if (!person) return null;
  const { accountId, name: full, email } = person;
  return { accountId, address: full ? `"${full.replace(/"/g, '')}" <${email}>` : email };
}

export const senderOf = (people: Address[]): string => people[0]?.n || people[0]?.e || 'Unknown';
