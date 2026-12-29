import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Check, Clock, Reply, TextCursorInput, X } from 'lucide-react';
import { api } from '../../app/ipc/commands';
import type { Address } from '../../app/ipc/types';
import { formatRowDate } from '../../lib/dates';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { participantsLabel, recipientsLabel } from '../../lib/names';
import { useKeymap } from '../../keymap/engine';
import { withShortcut } from '../../keymap/format';
import { useAccounts } from '../../stores/accountsStore';
import { useSelection } from '../../stores/selectionStore';
import { useUi } from '../../stores/uiStore';
import { useView } from '../../stores/viewStore';
import { Avatar } from '../../ui/Avatar';
import { Button } from '../../ui/Button';
import { IconButton } from '../../ui/IconButton';
import { hasBlockingSurface } from '../../ui/overlayStack';
import { ownAddresses } from '../addresses/senders';
import { aiName, useAi } from '../ai/aiStore';
import { findPlaceholders } from '../ai/answer';
import { ChooseAi } from '../ai/AiSettings';
import { isIdentity } from '../compose/replyContext';
import { FactLine } from '../facts/FactLine';
import { piecesOf, titleOf } from '../facts/facts';
import { markDone } from '../prepared/done';
import { runMailCommand, setListContext } from '../thread-list/listCommands';
import { rowKey } from '../thread-list/threadWindow';
import { dueText } from './due';
import type { Ready } from './ipc';
import { Learned } from './Learned';
import { peopleFor, senderFor, sendReply } from './sendReply';
import { helps, refOf, useForYou, useReady } from './store';
import { Tidy } from './Tidy';

const GROUPS: { kind: Ready['kind']; title: string }[] = [
  { kind: 'answer', title: 'Waiting for your answer' },
  { kind: 'do', title: 'To do' },
  { kind: 'promise', title: 'You said you would' },
  { kind: 'followUp', title: 'Nobody answered yet' },
];

/**
 * What the AI has ready: each with the text it would send and one key to say
 * yes. Nothing leaves without that.
 */
export function ForYouView({ accountIds, onClose }: { accountIds: string[]; onClose: () => void }) {
  const status = useAi((s) => s.status);
  // A rule can have a reply ready while nothing else is turned on.
  const waiting = useForYou((s) => s.items.length > 0);
  return (
    <div className="sift-ai-view sift-for-you">
      <header>
        <h2>For you</h2>
        <IconButton tip="Close" size="sm" onClick={onClose}>
          <X size={16} />
        </IconButton>
      </header>
      {!status?.provider ? (
        <Start />
      ) : helps(status) || waiting ? (
        <List accountIds={accountIds} />
      ) : (
        <TurnOn name={aiName(status.provider)} />
      )}
    </div>
  );
}

/** Before anything is connected: what it is good for, and how to begin. */
function Start() {
  const status = useAi((s) => s.status);
  return (
    <div className="sift-ai-scroll sift-for-you-start">
      <h3>Let your AI do the first half of your mail</h3>
      <ul>
        <li>
          <Reply size={16} strokeWidth={1.6} aria-hidden /> A reply ready for everybody who waits for one
        </li>
        <li>
          <TextCursorInput size={16} strokeWidth={1.6} aria-hidden /> The next words while you write
        </li>
        <li>
          <Clock size={16} strokeWidth={1.6} aria-hidden /> A nudge for people who haven’t answered
        </li>
      </ul>
      <p>
        You say yes to each one. Use the ChatGPT or Claude plan you already pay for, or a model of your own.
      </p>
      {status && (
        <div className="sift-ai-settings">
          <ChooseAi status={status} intro={false} />
        </div>
      )}
    </div>
  );
}

function TurnOn({ name }: { name: string }) {
  return (
    <div className="sift-ai-connect">
      <p>
        {name} is connected, and waits to be asked. It can also read new mail and have your replies ready.
      </p>
      <Button variant="primary" onClick={() => useUi.getState().setHandOver(true)}>
        Choose what it does
      </Button>
    </div>
  );
}

function List({ accountIds }: { accountIds: string[] }) {
  const { reading, loaded } = useForYou();
  const ready = useReady();
  // In the order they stand on screen, for the keys.
  const items = useMemo(() => GROUPS.flatMap((g) => ready.filter((i) => i.kind === g.kind)), [ready]);
  const focused = useSelection((s) => s.focusedKey);
  // The first one, however many come in above it, until the user goes to one.
  // When that is dealt with, the one that takes its place.
  const [picked, setPicked] = useState(false);
  const place = useRef(0);
  const found = picked ? items.findIndex((i) => rowKey(i.row) === focused) : 0;
  if (found >= 0) place.current = found;
  const current = items[Math.min(place.current, items.length - 1)];
  const rows = useMemo(() => items.map((i) => i.row), [items]);
  const scroller = useRef<HTMLDivElement>(null);

  const show = useCallback((item: Ready | undefined) => {
    useSelection.getState().setFocus(item ? rowKey(item.row) : null);
    useView.getState().setOpenThread(item && useView.getState().paneLayout !== 'off' ? refOf(item) : null);
  }, []);
  // The conversation is beside its answer, also when the one before is done.
  const at = current && rowKey(current.row);
  useEffect(() => {
    if (!loaded) return;
    const open = useView.getState().openThread;
    if (at && open && `${open.accountId}:${open.threadId}` === at) return;
    show(items.find((i) => rowKey(i.row) === at));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [at, loaded, show]);
  useEffect(() => {
    scroller.current?.querySelector('[data-current]')?.scrollIntoView({ block: 'nearest' });
  }, [at]);

  // Archiving, Done and the like work here as in any list.
  useEffect(() => setListContext({ rows, openPicker: () => {} }), [rows]);
  const pick = (item: Ready | undefined) => {
    setPicked(true);
    show(item);
  };
  const step = (by: number) => {
    const i = items.findIndex((x) => x === current);
    pick(items[Math.max(0, Math.min(items.length - 1, i + by))]);
  };
  const edit = (item: Ready | undefined) => {
    if (item) useView.getState().setOpenThread(refOf(item));
  };
  useKeymap('list', {
    focusNext: () => step(1),
    focusPrev: () => step(-1),
    open: () => edit(current),
    // What a rule had archived already is done with.
    archive: () =>
      void (current && !current.row.labelIds.includes('INBOX')
        ? markDone('list')
        : runMailCommand('archive', 'list')),
    done: () => void markDone('list'),
    trash: () => void runMailCommand('trash', 'list'),
    star: () => void runMailCommand('star', 'list'),
  });

  return (
    <div className="sift-ai-scroll" ref={scroller}>
      {reading > 0 && (
        <p className="sift-for-you-reading" role="status">
          <span aria-hidden />
          Reading your mail, {reading} to go
        </p>
      )}
      {GROUPS.map(({ kind, title }) => {
        const group = items.filter((i) => i.kind === kind);
        if (!group.length) return null;
        return (
          <section key={kind} aria-label={title}>
            <h3>
              {title} <span className="num">{group.length}</span>
            </h3>
            {group.map((item) => (
              <Item key={rowKey(item.row)} item={item} current={item === current} onShow={() => pick(item)} />
            ))}
          </section>
        );
      })}
      {loaded && !items.length && !reading && (
        <div className="sift-for-you-none">
          <span aria-hidden>
            <Check size={20} strokeWidth={1.8} />
          </span>
          <p>Nobody is waiting for you.</p>
        </div>
      )}
      {loaded && <Learned />}
      {loaded && <Tidy accountIds={accountIds} />}
    </div>
  );
}

function Item({ item, current, onShow }: { item: Ready; current: boolean; onShow: () => void }) {
  const { row, replies, kind, promise } = item;
  const account = useAccounts((s) => s.accounts.find((a) => a.id === row.accountId));
  const own = account ? ownAddresses([account]) : [];
  const [chosen, setChosen] = useState(0);
  const [sending, setSending] = useState(false);
  const [people, setPeople] = useState<Address[]>([]);
  const [from, setFrom] = useState<string>();
  const reply = replies[chosen] ?? replies[0];
  const due = promise?.due ? dueText(promise.due) : null;
  const gaps = reply ? findPlaceholders(reply.text) : [];
  const { accountId, id: threadId } = row;

  // Mail can ask for its answers to go somewhere else than where it is from.
  useEffect(() => {
    if (!current || !replies.length) return;
    let live = true;
    void api
      .thread_get(accountId, threadId)
      .then(({ messages }) => {
        const { to, cc } = peopleFor(item, messages);
        if (!live) return;
        setPeople([...to, ...cc]);
        setFrom(senderFor(accountId, messages)?.email);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [current, accountId, threadId]);

  const edit = () =>
    useUi.getState().setCompose({
      mode: kind === 'followUp' ? 'reply_all' : 'reply',
      thread: { accountId, threadId },
      chosen: reply?.text,
      facts: reply?.facts,
      write: promise && `I am now doing what I said I would: ${promise.text}.`,
    });
  const send = async () => {
    if (!reply || sending) return;
    if (gaps.length) return edit();
    setSending(true);
    const back = useForYou.getState().drop(item);
    if (!(await sendReply(item, reply.text))) back();
    setSending(false);
  };
  const sendRef = useRef(send);
  sendRef.current = send;
  useEffect(() => {
    if (!current || !reply) return;
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Enter' || !(e.ctrlKey || e.metaKey) || e.repeat || hasBlockingSurface()) return;
      e.preventDefault();
      void sendRef.current();
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [current, reply]);

  const who =
    (kind === 'followUp' || kind === 'promise' ? recipientsLabel(row.participants, own) : null) ??
    participantsLabel(row.participants, 1);
  const picture = row.participants.find((p) => !isIdentity(p, own)) ?? row.participants[0];
  return (
    <article
      className="sift-for-you-item"
      data-current={current || undefined}
      data-testid={`for-you-${row.id}`}
    >
      <button className="sift-for-you-what" aria-expanded={current} onClick={onShow}>
        <Avatar email={picture?.e ?? '?'} name={picture?.n} size={28} face={row.face} />
        <span>
          <b>{who}</b>
          {due ? (
            <time className="num" dateTime={promise!.due!} data-late={due.late || undefined}>
              {due.text}
            </time>
          ) : (
            <time className="num">{formatRowDate(promise?.saidAt ?? row.lastMessageAt)}</time>
          )}
          <span>{promise?.text ?? (row.line || decodeRfc2047(row.subject))}</span>
        </span>
      </button>
      {current && (
        <div className="sift-for-you-answer">
          {replies.length > 1 && (
            <div role="radiogroup" aria-label="Ways to answer">
              {replies.map((r, i) => (
                <button key={r.label} role="radio" aria-checked={i === chosen} onClick={() => setChosen(i)}>
                  {i < (item.byRules ?? 0) ? `Your rule “${r.label}”` : r.label}
                </button>
              ))}
            </div>
          )}
          {reply && (
            <blockquote>
              <small>
                {own.length > 1 && <span>From {from ?? '…'}</span>}
                <span>To {people.map((p) => p.e).join(', ') || '…'}</span>
              </small>
              {piecesOf(reply.text, reply.facts ?? []).map((piece, n) =>
                typeof piece === 'string' ? (
                  piece
                    .split(/(\[[^\]\n]+\])/)
                    .map((part, i) => (i % 2 ? <mark key={`${n}:${i}`}>{part}</mark> : part))
                ) : (
                  <span
                    key={n}
                    className="sift-fact"
                    title={titleOf(piece.fact)}
                    data-check={!piece.fact.sure}
                  >
                    {piece.fact.text}
                  </span>
                ),
              )}
            </blockquote>
          )}
          {!!reply?.facts?.length && <FactLine facts={reply.facts} />}
          {replies.length === 1 && !!item.byRules && reply && (
            <p className="sift-for-you-rule">Written because of your rule “{reply.label}”</p>
          )}
          <footer>
            {reply && (
              <Button
                size="sm"
                variant="primary"
                disabled={sending}
                onClick={() => void send()}
                title="Ctrl+Enter"
              >
                {gaps.length ? 'Fill in and send' : 'Send'}
              </Button>
            )}
            <Button size="sm" onClick={edit}>
              {reply ? 'Edit' : promise ? 'Write it' : 'Reply'}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              title={withShortcut('Done', 'd')}
              onClick={() => void markDone('list')}
            >
              {reply ? 'Not needed' : 'Done'}
            </Button>
          </footer>
        </div>
      )}
    </article>
  );
}
