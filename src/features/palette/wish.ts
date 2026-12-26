import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import type { Address, Contact } from '../../app/ipc/types';
import { useUi } from '../../stores/uiStore';
import { useView } from '../../stores/viewStore';
import { isValidEmail } from '../compose/recipients';
import { performSteps } from '../actions/steps';
import type { AiPlan } from '../ai/ipc';

export type Change = Extract<AiPlan, { kind: 'act' }>;
export type Message = Extract<AiPlan, { kind: 'write' }>;

/** Do every step as one gesture, so one undo takes all of them back. */
export async function perform(change: Change): Promise<void> {
  const open = useView.getState().openThread;
  await performSteps(change.steps, change.open ? (open ? [open] : []) : change.targets);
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
