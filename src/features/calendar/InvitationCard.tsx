import { useEffect, useState } from 'react';
import { Check, HelpCircle, X } from 'lucide-react';
import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import { on } from '../../app/ipc/events';
import { readSiftError } from '../../lib/siftError';
import { useSettings } from '../../stores/settingsStore';
import { dateOf, guestText, nameOf, theirText, whenText } from './days';
import { calendar, type Answer, type Invitation } from './ipc';

const ANSWERS: { answer: Answer; label: string; Icon: typeof Check; said: string }[] = [
  { answer: 'accepted', label: 'Yes', Icon: Check, said: 'You accepted' },
  { answer: 'tentative', label: 'Maybe', Icon: HelpCircle, said: 'You said maybe' },
  { answer: 'declined', label: 'No', Icon: X, said: 'You declined' },
];
const said = (answer: Answer): string => ANSWERS.find((a) => a.answer === answer)?.said ?? '';

/** The invitation a message carries, with the answer in reach. */
export function InvitationCard({ accountId, messageId }: { accountId: string; messageId: string }) {
  const [invitation, setInvitation] = useState<Invitation | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    const load = () =>
      calendar
        .invitation(accountId, messageId)
        .then((found) => live && setInvitation(found))
        // The message itself still says what it is about.
        .catch(() => {});
    void load();
    // An answer that leaves, fails or is cancelled changes what is shown.
    let off = () => {};
    on('outbox:state', () => void load())
      .then((unlisten) => {
        if (live) off = unlisten;
        else unlisten();
      })
      .catch(() => {});
    return () => {
      live = false;
      off();
    };
  }, [accountId, messageId]);

  if (!invitation) return null;
  const i = invitation;
  const now = Date.now();

  const undo = async (opId: number) => {
    try {
      const undone = await calendar.undoAnswer(opId);
      toast(undone ? 'Your answer was not sent.' : 'Your answer has already been sent.');
      setInvitation(await calendar.invitation(accountId, messageId));
    } catch (e) {
      toast.error(readSiftError(e).message);
    }
  };
  const answer = async (choice: Answer) => {
    setBusy(true);
    try {
      const { send, invitation: next } = await calendar.answer(accountId, messageId, choice);
      setInvitation(next);
      toast(said(choice), {
        action: { label: 'Undo', onClick: () => void undo(send.opId) },
        // As long as it can still be taken back, like any other message.
        duration: Math.max(4000, useSettings.getState().settings.undoSendDelay * 1000),
      });
    } catch (e) {
      toast.error(readSiftError(e).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <section
      className="sift-invite"
      aria-label="Invitation"
      data-kind={i.kind}
      data-old={i.outdated || undefined}
    >
      <header>
        <Leaf day={i.when.firstDay} />
        <div>
          <h2>{i.title || '(No title)'}</h2>
          <p>{whenText(i.when, now)}</p>
          {i.theirs && <p data-quiet>{theirText(i.theirs, i.when)}</p>}
          {i.before && <p data-quiet>{beforeText(i, now)}</p>}
        </div>
        <span>{stateText(i)}</span>
      </header>
      <Facts invitation={i} />
      {i.canAnswer ? (
        <footer>
          <div role="group" aria-label="Your answer">
            {ANSWERS.map(({ answer: choice, label, Icon }) => (
              <button
                key={choice}
                className="sift-chip-btn"
                aria-pressed={i.answer === choice}
                // It can be changed, but the same answer is not sent twice.
                disabled={busy || (i.answer === choice && i.delivery !== 'failed')}
                onClick={() => void answer(choice)}
              >
                <Icon size={15} strokeWidth={1.75} aria-hidden />
                {label}
              </button>
            ))}
          </div>
          <Standing invitation={i} />
        </footer>
      ) : (
        <Closed invitation={i} now={now} />
      )}
    </section>
  );
}

/** The day as a leaf of a calendar. The text beside it says the same in full. */
function Leaf({ day }: { day: string }) {
  const date = dateOf(day);
  return (
    <span className="sift-leaf" aria-hidden>
      <small>{date.toLocaleDateString(undefined, { month: 'short' })}</small>
      <b>{date.getDate()}</b>
    </span>
  );
}

function Facts({ invitation: i }: { invitation: Invitation }) {
  const rows: [string, React.ReactNode][] = [];
  if (i.repeats || i.single) rows.push(['Repeats', i.repeats ?? 'This is one day of a repeated event']);
  if (i.location && !i.location.includes(i.join?.url ?? '\n')) rows.push(['Place', i.location]);
  if (i.join) {
    const { url, service } = i.join;
    rows.push([
      'Call',
      <button key="call" className="sift-link" title={url} onClick={() => void api.app_open_url(url)}>
        Join {service}
      </button>,
    ]);
  }
  // Always with the address: the answer goes there, whoever sent the message.
  if (i.kind !== 'reply' && i.organizer) {
    rows.push(['From', [i.organizer.name, i.organizer.email].filter(Boolean).join(', ')]);
    const guests = i.people.filter((p) => p.email !== i.invited && p.email !== i.organizer?.email);
    if (guests.length) rows.push(['Guests', guestText(guests)]);
  }
  if (i.others) rows.push(['File', `Has ${i.others} more ${i.others === 1 ? 'event' : 'events'}`]);
  if (!rows.length) return null;
  return (
    <dl>
      {rows.map(([label, value]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

function stateText(i: Invitation): string {
  if (i.kind === 'cancel') return 'Cancelled';
  if (i.kind === 'reply') return 'Answer';
  if (i.kind === 'counter') return 'Other time';
  if (i.kind === 'event') return 'Event';
  if (i.outdated) return 'Replaced';
  if (i.changed) return 'Changed';
  return i.answer === 'none' ? 'New' : '';
}

function beforeText({ before }: Invitation, now: number): string {
  const when = before?.when && whenText(before.when, now);
  const place = before?.location == null ? null : before.location || 'no place';
  return `Before: ${[when, place].filter(Boolean).join(', ')}`;
}

/** What the user said so far. */
function Standing({ invitation: i }: { invitation: Invitation }) {
  if (i.delivery === 'failed')
    return <span role="alert">Your answer wasn’t sent. Choose it again to retry.</span>;
  if (i.answer !== 'none') return <span>{said(i.answer)}.</span>;
  if (i.earlier !== 'none') return <span>{said(i.earlier)} before it changed.</span>;
  return null;
}

/** Why there is nothing to answer. */
function Closed({ invitation: i, now }: { invitation: Invitation; now: number }) {
  const mine = i.answer === 'none' ? '' : ` ${said(i.answer)}.`;
  const who = i.people[0];
  let text = '';
  if (i.outdated) text = 'A newer message changed this invitation. Answer that one.';
  else if (i.kind === 'reply' && who)
    text = who.answer === 'none' ? `${nameOf(who)} hasn’t decided yet.` : guestText([who]);
  else if (i.kind === 'counter' && who) text = `${nameOf(who)} proposes this time instead.`;
  else if (i.kind !== 'request') return null;
  else if (i.mine) text = 'You organize this.';
  else if (!i.repeats && Math.max(i.when.end, i.when.start) < now) text = `This is over.${mine}`;
  else if (!i.invited) text = 'None of your addresses is on the guest list.';
  else text = 'It doesn’t say who to answer.';
  return <footer>{text}</footer>;
}
