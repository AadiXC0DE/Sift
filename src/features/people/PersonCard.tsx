import { useEffect, useState, type ReactNode, type RefObject } from 'react';
import { Copy } from 'lucide-react';
import { toast } from 'sonner';
import { formatMessageDate, formatRowDate } from '../../lib/dates';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { useAccounts } from '../../stores/accountsStore';
import { searchFor } from '../../stores/searchStore';
import { useView } from '../../stores/viewStore';
import { Avatar } from '../../ui/Avatar';
import { GhostTextarea, restOf } from '../../ui/GhostTextarea';
import { IconButton } from '../../ui/IconButton';
import { Spinner } from '../../ui/Spinner';
import { AiError } from '../ai/AiError';
import { AnswerText } from '../ai/AnswerText';
import { useAiFor } from '../ai/aiStore';
import type { AiSource } from '../ai/ipc';
import { useAiRun } from '../ai/useAiRun';
import { inAgenda, showEvent } from '../calendar/openEvent';
import { whenText } from '../calendar/days';
import { Leaf } from '../calendar/Leaf';
import { openMessage } from '../thread-view/showMessage';
import { LONGEST_NOTE, type Person, type Place } from './ipc';
import { useNote } from './useNote';

/** Rows of recent mail, besides the conversation that is open anyway. */
const CONVERSATIONS = 4;

/** Where the user stands with somebody. Every line leads to where it is. */
export function PersonCard({
  name,
  person,
  failed,
  face,
  accountId,
  messageId,
  onClose,
  escape,
}: {
  name: string;
  person: Person;
  /** Nothing could be looked up. */
  failed: boolean;
  /** The organization whose logo the message may carry. */
  face?: string;
  accountId: string;
  /** The message the card is on. */
  messageId: string;
  onClose: () => void;
  escape: RefObject<(() => void) | null>;
}) {
  const ai = useAiFor(accountId);
  const thread = useView((s) => s.openThread);
  const go = (run: () => void) => () => {
    onClose();
    run();
  };
  const at = (place: Place | null, text: (at: number) => string): ReactNode =>
    !place ? (
      'Never'
    ) : place.messageId === messageId && place.accountId === accountId ? (
      `${text(place.at)}, this message`
    ) : (
      <button className="sift-person-link" onClick={go(() => openMessage(place))}>
        {text(place.at)}
      </button>
    );
  const others = person.conversations.filter(
    (c) => c.threadId !== thread?.threadId || c.accountId !== thread?.accountId,
  );
  const recent = others.slice(0, CONVERSATIONS);
  const { meeting } = person;
  const copy = () =>
    navigator.clipboard.writeText(person.email).then(
      () => toast.success('Address copied'),
      () => toast.error('The clipboard is unavailable'),
    );

  return (
    <>
      <header>
        <Avatar email={person.email} name={name} size={48} face={face} />
        <div>
          <h2>{name || person.email}</h2>
          <p>
            <span>{person.email}</span>
            <IconButton tip="Copy address" size="sm" onClick={() => void copy()}>
              <Copy size={14} />
            </IconButton>
          </p>
        </div>
      </header>
      {failed ? (
        <p role="alert">Sift couldn’t look up your mail with them. Close this and try again.</p>
      ) : (
        <dl>
          {person.others.length > 0 && <Line label="Also">{person.others.join(', ')}</Line>}
          {person.first ? (
            <>
              <Line label="First mail">{at(person.first, longDate)}</Line>
              <Line label="They wrote">{at(person.theyWrote, formatMessageDate)}</Line>
              <Line label="You wrote">{at(person.youWrote, formatMessageDate)}</Line>
            </>
          ) : (
            <Line label="Mail">None, except in Trash or Spam</Line>
          )}
          {meeting && (
            <Line label="Meeting">
              <div className="sift-person-meeting">
                <Leaf day={meeting.firstDay} />
                <span>
                  {inAgenda(meeting) ? (
                    <button className="sift-person-link" onClick={go(() => showEvent(meeting))}>
                      {meeting.title || '(No title)'}
                    </button>
                  ) : (
                    meeting.title || '(No title)'
                  )}
                  <small>{whenText(meeting, Date.now())}</small>
                </span>
              </div>
            </Line>
          )}
          {ai && person.first && (
            <Line label="Open">
              <OpenWith person={person} ai={ai} onSource={(s) => go(() => openMessage(s))()} />
            </Line>
          )}
          <Line label="Note">
            <Note person={person} ai={ai} escape={escape} />
          </Line>
          {recent.length > 0 && (
            <Line label="Recent">
              <ul className="sift-person-rows">
                {recent.map((c) => (
                  <Row key={`${c.accountId}/${c.threadId}`} at={c.at} onOpen={go(() => openMessage(c))}>
                    {decodeRfc2047(c.subject) || '(No subject)'}
                  </Row>
                ))}
              </ul>
              {(person.more || others.length > recent.length) && (
                <button className="sift-link" onClick={go(() => searchFor(person.email))}>
                  All mail with them
                </button>
              )}
            </Line>
          )}
          {person.files.length > 0 && (
            <Line label="Files">
              <ul className="sift-person-rows">
                {person.files.map((f) => (
                  <Row key={f.name} at={f.at} onOpen={go(() => openMessage(f))}>
                    {f.name}
                  </Row>
                ))}
              </ul>
            </Line>
          )}
        </dl>
      )}
    </>
  );
}

const longDate = (at: number): string =>
  new Date(at).toLocaleDateString(undefined, { day: 'numeric', month: 'long', year: 'numeric' });

function Line({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}

function Row({ at, onOpen, children }: { at: number; onOpen: () => void; children: string }) {
  return (
    <li>
      <button className="sift-person-link" title={children} onClick={onOpen}>
        {children}
      </button>
      <time className="num">{formatRowDate(at)}</time>
    </li>
  );
}

const allAccounts = (): string[] => useAccounts.getState().accounts.map((a) => a.id);

/** Answers that were given, so opening the card again does not ask again. */
const answered = new Map<string, { text: string; sources: AiSource[] }>();
const MAX_KEPT = 30;

/** What is open with them, when the user asks. */
function OpenWith({
  person,
  ai,
  onSource,
}: {
  person: Person;
  ai: string;
  onSource: (source: AiSource) => void;
}) {
  const run = useAiRun();
  // A new message from either side makes it a new question.
  const key = [ai, person.email, person.theyWrote?.messageId, person.youWrote?.messageId].join('/');
  const kept = answered.get(key);
  const ask = async () => {
    const output = await run.start({ kind: 'openWith', accountIds: allAccounts(), email: person.email });
    if (!output) return;
    if (answered.size >= MAX_KEPT) answered.delete(answered.keys().next().value!);
    answered.set(key, { text: output.text, sources: output.sources ?? [] });
  };
  const text = kept?.text ?? run.text;
  if (text) {
    return (
      <>
        <AnswerText text={text} sources={kept?.sources ?? run.sources} onSource={onSource} named />
        {(kept || run.state === 'done') && <small>Written by {ai}. It can miss things.</small>}
      </>
    );
  }
  if (run.state === 'running') {
    return (
      <p className="sift-ai-wait" role="status">
        <Spinner size={12} />
        {run.sources.length ? `Reading ${run.sources.length} messages…` : 'Looking for your mail…'}
      </p>
    );
  }
  if (run.error) return <AiError error={run.error} onRetry={() => void ask()} />;
  return (
    <button className="sift-link" onClick={() => void ask()}>
      Find what’s open
    </button>
  );
}

function Note({
  person,
  ai,
  escape,
}: {
  person: Person;
  ai: string | null;
  escape: RefObject<(() => void) | null>;
}) {
  const { note, change, save, error } = useNote(person);
  const run = useAiRun();
  const [offer, setOffer] = useState('');
  const [nothing, setNothing] = useState(false);
  const waiting = run.state === 'running';
  const offered = restOf(offer, note) !== '';

  const settle = () => {
    setOffer('');
    run.reset();
  };
  const suggest = async () => {
    setNothing(false);
    // What is there already is not proposed again.
    if (!(await save())) return;
    const before = note.trimEnd();
    const output = await run.start({ kind: 'noteIdeas', accountIds: allAccounts(), email: person.email });
    if (!output) return;
    if (!output.text) return setNothing(true);
    if (before !== note) change(before);
    setOffer(before ? `${before}\n${output.text}` : output.text);
  };
  // The first Escape is for what is on offer, the next one for the card.
  useEffect(() => {
    escape.current = offered || waiting ? settle : null;
    return () => {
      escape.current = null;
    };
  });

  return (
    <>
      <GhostTextarea
        aria-label="Note"
        placeholder={
          ai
            ? `Private. ${ai} sees it only for drafts to them and suggestions here.`
            : 'Private. It stays on this computer.'
        }
        maxLength={LONGEST_NOTE}
        value={note}
        onChange={change}
        offer={offer}
        waiting={waiting}
        onSettled={settle}
      />
      {error && <p role="alert">Not saved. {error}</p>}
      {run.error ? (
        <AiError error={run.error} onRetry={() => void suggest()} />
      ) : waiting ? (
        <p className="sift-ai-wait" role="status">
          {run.sources.length ? `Reading ${run.sources.length} messages…` : 'Looking for your mail…'}
          <button className="sift-link" onClick={settle}>
            Stop
          </button>
        </p>
      ) : offered ? (
        <p>
          <button
            className="sift-link"
            onClick={() => {
              change(offer);
              settle();
            }}
          >
            Use it
          </button>
          <button className="sift-link" onClick={settle}>
            No thanks
          </button>
        </p>
      ) : nothing ? (
        <p role="status">Your mail says nothing more worth noting.</p>
      ) : (
        ai &&
        person.first && (
          <button className="sift-link" onClick={() => void suggest()}>
            Suggest from our mail
          </button>
        )
      )}
    </>
  );
}
