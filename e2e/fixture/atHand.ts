/**
 * A stand-in for `at_hand`: what the Rust side finds in the demo mailbox, on
 * the days after the browser's own today, and facts of a test's own.
 */
import type { ThreadDetail } from '../../src/app/ipc/types';
import type { Card, Coming, Fact, FreshCode, Leg, Moment, OldCode } from '../../src/features/at-hand/ipc';
import { dayKey, startOfDay } from '../../src/features/calendar/days';
import { emit } from './bus';
import type { FixtureDb, FixtureThread } from './dataset';

const MINUTE = 60_000;
const DAY = 86_400_000;
const loaded = Date.now();
const day = (plus: number) => dayKey(new Date(startOfDay(loaded, plus)));
const there = (local: string, zone?: string): Moment => {
  if (!zone) return { local, at: null };
  const utc = new Date(`${local}:00Z`).getTime();
  const clock = new Date(utc).toLocaleString('sv-SE', { timeZone: zone });
  return { local, at: utc - (new Date(`${clock.replace(' ', 'T')}Z`).getTime() - utc) };
};
const place = (name: string, code: string | null = null, address: string | null = null) => ({
  name,
  code,
  address,
});
const ARN = place('Stockholm Arlanda', 'ARN');
const LIS = place('Lisbon', 'LIS');
const NOTHING = { seat: null, coach: null, gate: null, terminal: null, platform: null };
const flight = (number: string, seat: string, from: typeof ARN, to: typeof ARN, start: Moment, end: Moment) =>
  ({ ...NOTHING, number, seat, from, to, start, end }) satisfies Leg;

/** By conversation, for the demo mailbox. */
const DEMO: Record<string, Fact> = {
  'h-code': { kind: 'code', code: '482913', until: loaded + 9 * MINUTE, stated: true },
  'h-parcel': {
    kind: 'parcel',
    what: 'Linen tablecloth, sage',
    shop: 'Hearth & Loom',
    carrier: 'UPS',
    number: '1Z999AA10123456784',
    link: 'https://www.ups.com/track?tracknum=1Z999AA10123456784',
    day: day(1),
    window: ['13:00', '15:00'],
    state: 'sent',
  },
  'h-flight': {
    kind: 'trip',
    mode: 'flight',
    by: 'Aerolane',
    reference: 'K7PWQX',
    cancelled: false,
    barcode: null,
    legs: [
      flight(
        'AE 1166',
        '14C',
        ARN,
        LIS,
        there(`${day(5)}T09:05`, 'Europe/Stockholm'),
        there(`${day(5)}T12:25`, 'Europe/Lisbon'),
      ),
      flight(
        'AE 1167',
        '12A',
        LIS,
        ARN,
        there(`${day(9)}T13:15`, 'Europe/Lisbon'),
        there(`${day(9)}T18:35`, 'Europe/Stockholm'),
      ),
    ],
  },
  'h-table': {
    kind: 'booking',
    what: 'table',
    name: 'Osteria Lume',
    place: 'Bondegatan 14, Stockholm',
    start: there(`${day(2)}T19:30`),
    end: null,
    people: 2,
    seat: null,
    reference: 'TV-9921',
    cancelled: false,
    barcode: null,
  },
  'h-bill': {
    kind: 'bill',
    who: 'Halden Energy',
    amount: '€84.20',
    currency: null,
    day: day(2),
    number: '90077123',
    paid: false,
  },
  'h-oldcode-1': { kind: 'code', code: '920617', until: loaded - 3 * DAY, stated: true },
  'h-oldcode-2': { kind: 'code', code: '551204', until: loaded - 5 * DAY, stated: true },
};

/** The facts of a test, by conversation. */
const own = new Map<string, Fact[]>();
const hidden = new Set<string>();

const floating = (m: Moment) =>
  m.at ?? new Date(m.local.length > 10 ? m.local : `${m.local}T00:00`).getTime();
function times(start: Moment, end: Moment | null) {
  const allDay = start.local.length <= 10;
  const from = floating(start);
  const to = allDay ? startOfDay(floating(end ?? start), 1) : Math.max(from, end ? floating(end) : from);
  const key = (ms: number) => dayKey(new Date(ms));
  return { start: from, end: to, allDay, firstDay: key(from), lastDay: key(Math.max(from, to - 1)) };
}

export function atHandInbox(database: () => FixtureDb) {
  const facts = (t: FixtureThread): Fact[] => {
    if (
      database().settings.atHand === false ||
      hidden.has(t.id) ||
      t.labelIds.some((l) => l === 'SPAM' || l === 'TRASH')
    )
      return [];
    const demo = database().scenario === 'demo' ? DEMO[t.id] : undefined;
    return own.get(t.id) ?? (demo ? [demo] : []);
  };
  const newest = (t: FixtureThread) => {
    const all = database().messages.filter((m) => m.accountId === t.accountId && m.threadId === t.id);
    return all.filter((m) => !m.isDraft && !m.isSentByMe).sort((a, b) => b.internalDate - a.internalDate)[0];
  };
  const cards = (t: FixtureThread): Card[] => {
    const message = newest(t);
    const domain = message?.from.e.split('@')[1] ?? '';
    return message ? facts(t).map((fact) => ({ messageId: message.id, domain, fact })) : [];
  };
  const within = (accountIds: unknown) =>
    database().threads.filter((t) => (accountIds as string[]).includes(t.accountId));
  const coming = (t: FixtureThread): Coming[] =>
    cards(t).flatMap(({ messageId, fact }) => {
      if (fact.kind === 'code') return [];
      const item = (start: Moment, end: Moment | null, leg = 0, ends = false): Coming => ({
        ...times(start, end),
        accountId: t.accountId,
        threadId: t.id,
        messageId,
        leg,
        ends,
        fact,
      });
      switch (fact.kind) {
        case 'bill':
          return fact.paid ? [] : [item({ local: fact.day, at: null }, null)];
        case 'booking':
          return fact.cancelled ? [] : [item(fact.start, fact.end)];
        case 'parcel': {
          if (!fact.day || fact.state === 'delivered') return [];
          const at = (time: string): Moment => ({ local: `${fact.day}T${time}`, at: null });
          return [
            fact.window
              ? item(at(fact.window[0]), at(fact.window[1]))
              : item({ local: fact.day, at: null }, null),
          ];
        }
        case 'trip':
          if (fact.cancelled) return [];
          return fact.legs.flatMap((l, i) =>
            fact.mode === 'car'
              ? [item(l.start, null, i), ...(l.end ? [item(l.end, null, i, true)] : [])]
              : [item(l.start, l.end, i)],
          );
      }
    });
  const codesIn = (accountIds: unknown) =>
    within(accountIds).flatMap((t) =>
      cards(t).flatMap(({ messageId, fact }) =>
        fact.kind === 'code' ? [{ t, messageId, fact, from: newest(t).from.n ?? newest(t).from.e }] : [],
      ),
    );
  return {
    detail: (t: FixtureThread): Pick<ThreadDetail, 'atHand'> => {
      const all = cards(t);
      return all.length ? { atHand: all } : {};
    },
    commands: {
      at_hand_codes: (args: Record<string, unknown>): FreshCode[] =>
        codesIn(args.accountIds)
          .filter((c) => c.fact.until > Date.now())
          .sort((a, b) => b.t.lastMessageAt - a.t.lastMessageAt)
          .map(({ t, messageId, fact, from }) => ({
            accountId: t.accountId,
            threadId: t.id,
            messageId,
            from,
            code: fact.code,
            until: fact.until,
          })),
      at_hand_of_thread: (args: Record<string, unknown>): Card[] => {
        const t = database().threads.find((x) => x.accountId === args.accountId && x.id === args.threadId);
        return t ? cards(t) : [];
      },
      at_hand_coming: (args: Record<string, unknown>): Coming[] =>
        within(args.accountIds)
          .flatMap(coming)
          .filter((c) => c.start < Number(args.to) && Math.max(c.end, c.start + 1) > Number(args.from))
          .sort((a, b) => a.start - b.start || Number(b.allDay) - Number(a.allDay)),
      at_hand_old_codes: (args: Record<string, unknown>): OldCode[] =>
        codesIn(args.accountIds)
          .filter((c) => c.fact.until < Date.now() - DAY && c.t.labelIds.includes('INBOX'))
          .map(({ t, from }) => ({ accountId: t.accountId, threadId: t.id, from })),
      at_hand_hide: (args: Record<string, unknown>) => {
        const m = database().messages.find((x) => x.id === args.messageId);
        if (m && args.hidden) hidden.add(m.threadId);
        else if (m) hidden.delete(m.threadId);
        emit('facts:changed', null);
      },
    },
  };
}

export const atHandControl = {
  /** Say what is in the newest message of a conversation. */
  put: (threadId: string, facts: Fact[]) => {
    own.set(threadId, facts);
    emit('facts:changed', null);
  },
};
