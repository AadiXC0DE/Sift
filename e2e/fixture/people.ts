/** A stand-in for the card about a person: the same facts, from the fixture mailbox. */
import type { Meeting, Person, Place } from '../../src/features/people/ipc';
import type { AgendaEvent } from '../../src/features/calendar/ipc';
import type { FixtureDb, FixtureMessage } from './dataset';

const DAY = 86_400_000;
const NOTES = 'sift-fixture-notes';

const read = (): Record<string, string> => {
  try {
    return JSON.parse(localStorage.getItem(NOTES) ?? '{}') as Record<string, string>;
  } catch {
    return {};
  }
};

/** Jonas once put this address of his in Cc. */
const OTHERS: Record<string, string[]> = { 'jonas@brightline.example': ['jonas.weber@post.example'] };

export function peopleCommands(
  database: () => FixtureDb,
  agenda: (args: { from: number; to: number }) => AgendaEvent[],
) {
  return {
    person_get: (args: Record<string, unknown>): Person => {
      const email = (args.email as string).toLowerCase();
      const db = database();
      const gone = (m: FixtureMessage) =>
        m.labelIds.some((l) => l === 'TRASH' || l === 'SPAM' || l === 'DRAFT');
      const all = db.messages.filter((m) => !gone(m)).sort((a, b) => b.internalDate - a.internalDate);
      const received = all.filter((m) => m.from.e.toLowerCase() === email && !m.isSentByMe);
      const sent = all.filter((m) => m.isSentByMe && m.to.some((a) => a.e.toLowerCase() === email));
      const both = [...received, ...sent].sort((a, b) => b.internalDate - a.internalDate);
      const place = (m?: FixtureMessage): Place | null =>
        m ? { accountId: m.accountId, threadId: m.threadId, messageId: m.id, at: m.internalDate } : null;
      const newest = both.filter((m, i) => both.findIndex((o) => o.threadId === m.threadId) === i);
      const isThem = (p: { email: string } | null) => p?.email.toLowerCase() === email;
      const now = Date.now();
      const next = agenda({ from: now, to: now + 56 * DAY }).find(
        (e) => e.end > now && (isThem(e.organizer) || e.people.some(isThem)),
      );
      return {
        email,
        others: OTHERS[email] ?? [],
        first: place(both.at(-1)),
        theyWrote: place(received[0]),
        youWrote: place(sent[0]),
        conversations: newest.slice(0, 5).map((m) => ({ ...place(m)!, subject: m.subject })),
        more: newest.length > 5,
        files: both
          .flatMap((m) => m.attachments.map((a) => ({ ...place(m)!, name: a.filename ?? '' })))
          .slice(0, 4),
        note: read()[email] ?? '',
        meeting: next ? (next as Meeting) : null,
      };
    },
    person_note_set: (args: Record<string, unknown>) => {
      const [address] = args.addresses as string[];
      const notes = read();
      const note = args.note as string;
      if (note.trim()) notes[address] = note;
      else delete notes[address];
      localStorage.setItem(NOTES, JSON.stringify(notes));
    },
  };
}
