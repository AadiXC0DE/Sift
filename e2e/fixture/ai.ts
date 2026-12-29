/** A stand-in for the AI commands: fixed answers, streamed a word at a time. */
import type { ThreadRow } from '../../src/app/ipc/types';
import type {
  AiConnection,
  AiPlan,
  AiStep,
  CatchUpItem,
  AiEvent,
  AiOutput,
  AiStatus,
  AiTask,
  Lesson,
  AiSource,
  Ledger,
} from '../../src/features/ai/ipc';
import { preparedToday } from './prepared';
import type { Channel } from './tauri-core';

const params = new URLSearchParams(window.location.search);

const demo = params.get('scenario') === 'demo';

let status: AiStatus = {
  provider: !params.has('ai') ? null : demo ? 'claude_code' : 'chatgpt',
  model: !params.has('ai') ? '' : demo ? 'opus' : 'gpt-main',
  baseUrl: '',
  account: params.has('ai') ? 'ada@example.com' : '',
  style: '',
  excludedAccounts: [],
  hasClaudeCode: true,
  hasCodex: true,
  hasOpencode: true,
  prepareInbox: params.has('ready'),
  prepareLimit: 100,
  complete: params.has('ready') || params.has('complete'),
  followUps: params.has('ready'),
  needsSetup: params.has('more'),
  prepared: preparedToday(),
  chatgptAccounts: [],
  promises: params.has('ready'),
  learn: params.has('ready'),
  onThisComputer: false,
};
let failure: { code: string; message: string; retryable: boolean } | null = null;
const cancelled = new Set<string>();
const tasks: AiTask[] = [];

const learned: Lesson[] = params.has('learned')
  ? [
      { id: 2, text: 'Start with the name alone, without “Hi”', seen: false },
      { id: 1, text: 'Leave out the sentence that says thank you', seen: true },
    ]
  : [];

const QUIET = { onmessage: () => {} } as unknown as Channel<AiEvent>;
const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function write(id: string, text: string, onEvent: Channel<AiEvent>): Promise<string> {
  for (const delta of text.match(/\S+\s*/g) ?? []) {
    if (cancelled.has(id)) throw { code: 'ai_cancelled', message: 'Stopped.', retryable: false };
    onEvent.onmessage({ kind: 'text', delta });
    await pause(40);
  }
  return text;
}

const SUMMARY = `Priya needs a decision on the venue before Friday. Everyone agrees on the date, and the budget went up once.
- The offsite is on 14 May in Lisbon
- The budget is now €12,000, up from €10,000
* Confirm the venue by Friday
* Send Priya the guest list`;

const PREPARE = `Mei wants to walk through the booking screens and settle her three notes before the next build [1].
- Mei: waits for an answer on whether Thursday at three still works [1]
- Leila: her photos for the case study are ready to use [2]
* Send Mei the changed screens before you meet [1]`;

/** Claude's own words from `judge_prepare`; only the weekday follows the clock of the tests. */
const PREPARE_NUMBERS = `The meeting on Thursday at 15:00 with Samuel Osei is about the Q4 numbers. After the December hours were fixed, the totals now add up [1][2], so what's left is probably confirming the figures as final.
- Samuel Osei: confirmed the totals add up and corrected row 14 in the shared sheet from Tern to Brightline [2]. You haven't replied yet, so it may be worth checking his correction before Thursday.`;

const OPEN_WITH = `* Countersign the contract for the second phase and send it back this week, so the first payment can be released [1]
* Say whether the new kick-off time works, a day later than planned [2]`;

const NOTE_IDEAS = `Second phase starts 2 March 2026, for six weeks
Review every second Thursday`;

type Line = Pick<CatchUpItem, 'line' | 'needs'>;

const CATCH_UP: Line[] = [
  { needs: 'reply', line: 'Asks whether Friday at three still works for the review' },
  { needs: 'reply', line: 'Needs the guest list before the venue can be booked' },
  { needs: 'action', line: 'The lease is ready to sign and expires on Monday' },
  { needs: 'nothing', line: 'The deploy went out and all checks passed' },
  { needs: 'nothing', line: 'Shared photos from the weekend' },
];

/** Claude’s own words again. */
const DEMO_CATCH_UP: (Line & { id: string })[] = [
  {
    id: 'w-offsite',
    needs: 'reply',
    line: 'Train and station pickup confirmed; €12,000 total, deposit due Friday. Budget and guest list needed.',
  },
  {
    id: 'w-review',
    needs: 'reply',
    line: 'Three notes on booking screens; asks if Thursday at three still works for review.',
  },
  { id: 'h-mum', needs: 'reply', line: 'Invitation to Sunday lunch at one with your brother; fish soup.' },
  {
    id: 'w-contract',
    needs: 'action',
    line: 'Signed phase two contract sent, start moved to 2 March; countersign this week.',
  },
  {
    id: 'w-shelves',
    needs: 'followUp',
    line: 'Still waiting for Elin’s quote and start date for the oak shelves.',
  },
];

/** Claude's own words about the demo mailbox, from `judge_prompts` in ai/tasks.rs. */
const DEMO_SUMMARY = `Priya has found a farmhouse outside Lisbon for the team offsite on 14 to 16 May, and everyone has agreed to the dates. The owner is holding the dates until Friday and needs a deposit by then.
- The farmhouse sleeps fourteen; the price is now €12,000 with food, pickup and one extra room, up from about €10,000.
- There is a train from the airport, and the owner will pick everyone up from the station.
- Friday stays free of sessions so people can see the city.
* Confirm the €12,000 budget to Priya before Friday.
* Send Priya the guest list so she can pass the names to the owner.`;
const DEMO_NOTICE =
  "Either side can terminate the second-phase agreement with Brightline by giving 45 days notice [2]. There's no deadline for terminating; the notice period is what applies, in the contract Jonas Weber sent on Friday with the start date moved to 2 March [1].";
const DEMO_ANSWER =
  'The Brightline contract for the second phase needs your countersignature. Jonas Weber sent it today as brightline-phase-2.pdf and asked you to sign and return it this week so finance can release the first payment [1]. He changed the start date to 2 March and says everything else is as agreed [1].';

/** Reads a few sentences the way `act` in the backend answers them. */
function plan(wish: string, rows: ThreadRow[]): AiPlan {
  if (/^tell/.test(wish)) {
    return { kind: 'write', open: false, to: 'jonas', subject: 'Friday', say: 'Friday works' };
  }
  if (/^when/i.test(wish)) return { kind: 'rule' };
  if (/^photos/.test(wish)) return { kind: 'find', search: 'has:attachment' };
  if (/^(what|who)/.test(wish)) return { kind: 'answer' };
  const steps: AiStep[] = [{ what: /delete/.test(wish) ? 'trash' : 'archive', label: '', until: null }];
  if (/read/.test(wish)) steps.unshift({ what: 'markRead', label: '', until: null });
  const inbox = rows.filter((r) => r.labelIds.includes('INBOX'));
  const found = /nothing/.test(wish)
    ? []
    : demo && /newsletters/.test(wish)
      ? inbox.filter(
          (r) => /news|digest|weekly|offers|events/.test(r.participants[0]?.e ?? '') && r.unreadCount > 0,
        )
      : inbox.slice(2, 9);
  return {
    kind: 'act',
    open: / this /.test(wish),
    steps,
    search: 'before:2026-01-01',
    targets: found.map((r) => ({ accountId: r.accountId, threadId: r.id })),
    rows: found.slice(0, 6),
    more: false,
  };
}

/** Claude's own replies to Jonas in the demo mailbox, from `judge_prompts`. */
const REPLIES = [
  {
    label: 'Ask about twelve weeks',
    text: "Hi Jonas,\n\nThanks for sending it. One thing before I sign: the contract says twelve weeks for the design and build, but we agreed six weeks when we spoke. Is twelve intended, or should it be six? Once that's clear I'll countersign and send it straight back.\n\nNora",
  },
  {
    label: 'Countersign and send back',
    text: "Hi Jonas,\n\nThanks, I'll countersign it and send it back by [day].\n\nNora",
  },
  {
    label: 'Need more time',
    text: "Hi Jonas,\n\nThanks for sending it. I can't get to it this week. I'll review it and send it back by [date].\n\nNora",
  },
];

/** From `judge_big_questions`. */
function ledger(all: ThreadRow[]): Ledger {
  const invoice = all.find((t) => t.id === 'w-invoice') ?? all[0];
  const source = (subject: string, daysAgo: number, t = invoice): AiSource => ({
    n: 1,
    accountId: t.accountId,
    threadId: t.id,
    messageId: `${subject}-${daysAgo}`,
    from: 'Print Works',
    subject,
    at: Date.now() - daysAgo * 86_400_000,
  });
  const eur = { who: 'Print Works', currency: 'EUR', sure: true };
  return {
    title: 'Paid to Print Works in the last year',
    sum: true,
    read: 41,
    more: false,
    lines: [
      {
        ...eur,
        what: 'Business cards, invoice 1998',
        day: '2025-02-24',
        amount: 21_250,
        source: source('Payment received', 325),
        also: [source('Invoice 1998', 337)],
      },
      {
        ...eur,
        what: 'Brochure, 2,000 copies',
        day: '2025-05-09',
        amount: 390_000,
        source: source('Our offer', 251),
        out: 'Only an offer, nobody accepted it',
      },
      {
        ...eur,
        what: 'Window lettering, invoice 2044',
        day: '2025-09-17',
        amount: 62_500,
        source: source('Invoice 2044', 120),
      },
      {
        ...eur,
        what: 'Posters, invoice 2071',
        day: '2026-01-14',
        amount: 184_000,
        source: source('Invoice 2071 is due on Friday', 1),
      },
      {
        ...eur,
        what: 'Credit for damaged posters',
        day: '2026-01-14',
        amount: -4_000,
        source: source('Credit note', 1),
      },
    ],
  };
}

export const aiStatus = (): AiStatus => ({
  ...status,
  prepared: preparedToday(),
  rulesWith: JSON.parse(localStorage.getItem('fixture:rules') ?? '{}').with ?? null,
});

export function aiCommands(threads: () => ThreadRow[], onPreferences: (before: AiStatus) => void) {
  let allowed = false;
  const mcpStatus = () => ({
    allowed,
    program: 'C:\\Users\\Nora\\AppData\\Local\\Sift\\sift.exe',
    lastUse: allowed ? { app: 'Claude Code', at: Date.now() } : null,
  });
  return {
    mcp_status: mcpStatus,
    mcp_allow: (args: Record<string, unknown>) => {
      allowed = args.on === true;
      return mcpStatus();
    },
    ai_status: aiStatus,
    ai_connect: async (args: Record<string, unknown>) => {
      const connection = args.connection as AiConnection;
      await pause(150);
      if (cancelled.has(args.id as string))
        throw { code: 'ai_cancelled', message: 'Stopped.', retryable: false };
      if (connection.apiKey === 'wrong') {
        throw {
          code: 'ai_failed',
          message: 'The AI didn’t accept the sign-in. Connect it again in Settings.',
          retryable: false,
        };
      }
      status = {
        ...status,
        provider: connection.provider,
        model: connection.provider === 'claude_code' ? 'opus' : 'gpt-main',
        account: connection.apiKey ? '' : 'ada@example.com',
        baseUrl: connection.baseUrl ?? '',
        onThisComputer: !!connection.baseUrl,
        needsSetup: params.has('asks'),
      };
      return status;
    },
    ai_disconnect: () => {
      status = { ...status, provider: null, model: '', account: '', baseUrl: '' };
      return { status, confirmed: true };
    },
    ai_models: () =>
      status.provider === 'claude_code'
        ? [
            { id: 'opus', name: 'Claude Opus' },
            { id: 'sonnet', name: 'Claude Sonnet' },
          ]
        : [
            { id: 'gpt-main', name: 'GPT Main' },
            { id: 'gpt-small', name: 'GPT Small' },
          ],
    ai_update: (args: Record<string, unknown>) => {
      const before = status;
      const { setUp, ...change } = args.preferences as Partial<AiStatus> & { setUp?: true };
      status = { ...status, ...change, ...(setUp ? { needsSetup: false } : {}) };
      if ('prepareInbox' in (args.preferences as object) || status.prepareInbox) onPreferences(before);
      return aiStatus();
    },
    ai_draft_sent: () => null,
    lessons_list: () => [...learned],
    lessons_put: (args: Record<string, unknown>) => {
      const text = (args.text as string).trim();
      const at = learned.findIndex((l) => l.id === args.id);
      if (at >= 0) learned.splice(at, 1, ...(text ? [{ ...learned[at], text, seen: true }] : []));
      else if (text) learned.unshift({ id: Date.now(), text, seen: true });
      return [...learned];
    },
    lessons_seen: () => void learned.forEach((l) => (l.seen = true)),
    ai_cancel: (args: Record<string, unknown>) => void cancelled.add(args.id as string),
    ai_run: async (args: Record<string, unknown>): Promise<AiOutput> => {
      const id = args.id as string;
      const task = args.task as AiTask;
      const onEvent = args.onEvent as Channel<AiEvent>;
      tasks.push(task);
      await pause(60);
      if (failure) {
        const error = failure;
        failure = null;
        throw error;
      }
      switch (task.kind) {
        case 'summary':
          return { text: await write(id, demo ? DEMO_SUMMARY : SUMMARY, onEvent) };
        case 'draft':
          if (/print|cost/i.test(task.subject + task.wish)) {
            const invoice = threads().find((t) => t.id === 'w-invoice') ?? threads()[0];
            const from = {
              n: 1,
              accountId: invoice.accountId,
              threadId: invoice.id,
              messageId: `${invoice.id}-1`,
              from: 'Print Works',
              subject: 'Invoice 2071 is due on Friday',
              at: invoice.lastMessageAt,
            };
            onEvent.onmessage({ kind: 'searching', searches: ['from:printworks invoice'] });
            await pause(500);
            const said = 'Invoice 2071 for €1,840.00 is due on Friday.';
            return {
              text: await write(
                id,
                'Hi Samuel,\n\nIt was €1,840 this time, due on 23 January.\n\nNora',
                onEvent,
              ),
              facts: [
                { text: '€1,840', sure: true, said, source: from },
                { text: '23 January', sure: false, said, source: from },
              ],
            };
          }
          return {
            text: await write(id, 'Hi,\n\nFriday works for me. I can be there at [time].\n\nThanks', onEvent),
          };
        case 'act':
          return { text: '', plan: plan(task.wish, threads()) };
        case 'replies':
          return { text: '', replies: REPLIES };
        case 'continue':
          return {
            text: await write(id, 'and I will bring the signed contract.', task.brief ? QUIET : onEvent),
          };
        case 'style':
          return {
            text: await write(
              id,
              'I open with “Hi” and a first name, keep it to a few short sentences, and sign off with just my name.',
              onEvent,
            ),
          };
        case 'translate':
          return { text: await write(id, 'Hello Ada,\n\nthe translated message.', onEvent) };
        case 'rule':
          if (/important/.test(task.wish)) {
            throw {
              code: 'ai_failed',
              message: 'It isn’t clear which mail that is. Say who it is from or what it is about.',
              retryable: false,
            };
          }
          if (/client/.test(task.wish)) {
            const [, label = 'Invoices'] = /label it (\w+)/i.exec(task.wish) ?? [];
            return {
              text: '',
              rule: {
                name: 'Client invoices',
                match: 'all',
                conditions: [{ field: 'about', op: 'means', value: 'a client who asks for an invoice' }],
                actions: [
                  { kind: 'addLabel', label, value: '' },
                  { kind: 'draftReply', label: '', value: 'It goes out on Friday' },
                ],
              },
            };
          }
          return {
            text: '',
            rule: {
              name: 'File receipts',
              match: 'all',
              conditions: [{ field: 'subject', op: 'contains', value: 'receipt' }],
              actions: [
                { kind: 'addLabel', label: task.labels[0] ?? '', value: '' },
                { kind: 'archive', label: '', value: '' },
              ],
            },
          };
        case 'prepare': {
          const numbers = threads().find((t) => t.id === 'w-numbers');
          if (numbers && task.event.uid !== 'demo-1') {
            const cited = ['You', 'Samuel Osei'].map((from, i) => ({
              n: i + 1,
              accountId: numbers.accountId,
              threadId: numbers.id,
              messageId: `w-numbers-${i + 1}`,
              from,
              subject: numbers.subject,
              at: numbers.lastMessageAt - (1 - i) * 3_600_000,
            }));
            onEvent.onmessage({ kind: 'sources', sources: cited });
            await pause(100);
            return { text: await write(id, PREPARE_NUMBERS, onEvent), sources: cited };
          }
          const own = ['w-review', 'w-photos'].flatMap((t) => threads().filter((x) => x.id === t));
          const sources = (own.length ? own : threads().slice(0, 2)).map((t, i) => ({
            n: i + 1,
            accountId: t.accountId,
            threadId: t.id,
            messageId: `${t.id}-1`,
            from: t.participants[0]?.n ?? 'Someone',
            subject: t.subject,
            at: t.lastMessageAt,
          }));
          onEvent.onmessage({ kind: 'sources', sources });
          await pause(300);
          return { text: await write(id, PREPARE, onEvent), sources };
        }
        case 'openWith': {
          const own = ['w-contract', 'w-kickoff'].flatMap((t) => threads().filter((x) => x.id === t));
          const sources = (own.length ? own : threads().slice(0, 2)).map((t, i) => ({
            n: i + 1,
            accountId: t.accountId,
            threadId: t.id,
            messageId: t.id === 'w-kickoff' ? 'w-kickoff-2' : `${t.id}-1`,
            from: t.participants[0]?.n ?? 'Someone',
            subject: t.subject,
            at: t.lastMessageAt,
          }));
          onEvent.onmessage({ kind: 'sources', sources });
          await pause(200);
          return { text: await write(id, OPEN_WITH, onEvent), sources };
        }
        case 'noteIdeas':
          await pause(400);
          return { text: NOTE_IDEAS };
        case 'rewrite':
          // Long enough to be stopped in the middle.
          return {
            text: await write(
              id,
              /more/.test(task.change)
                ? 'Friday works for me. I can be there at ten and bring the plans, the list of guests and the offer from the caterer.'
                : 'Friday works.',
              onEvent,
            ),
          };
        case 'ask': {
          if (/how much|all /i.test(task.question)) {
            onEvent.onmessage({
              kind: 'searching',
              searches: ['printworks invoice OR receipt after:2025-01-01'],
            });
            for (const done of [0, 16, 32, 41]) {
              onEvent.onmessage({ kind: 'reading', done, total: 41 });
              await pause(250);
            }
            const all = threads();
            return { text: 'Paid to Print Works in the last year: 2637.50 EUR in 4', ledger: ledger(all) };
          }
          const terminate = demo && /terminate/.test(task.question);
          onEvent.onmessage({
            kind: 'searching',
            searches: terminate
              ? ['contract notice period', 'contract termination notice', 'cancellation']
              : demo
                ? ['signature OR countersign OR contract']
                : ['invoice', 'subject:receipt'],
          });
          await pause(60);
          const contract = threads().find((t) => t.id === 'w-contract');
          const sources = (contract ? [contract] : threads().slice(0, 3)).map((t, i) => ({
            n: i + 1,
            accountId: t.accountId,
            threadId: t.id,
            messageId: `${t.id}-m`,
            from: t.participants[0]?.n ?? 'Someone',
            subject: t.subject,
            at: t.lastMessageAt,
          }));
          if (contract && terminate) {
            const file = { ...sources[0], n: 2, file: 'brightline-phase-2.pdf' };
            onEvent.onmessage({ kind: 'sources', sources: [...sources, file] });
            const text = DEMO_NOTICE;
            return { text: await write(id, text, onEvent), sources: [...sources, file], rows: [contract] };
          }
          onEvent.onmessage({ kind: 'sources', sources });
          const text = await write(
            id,
            contract
              ? DEMO_ANSWER
              : 'Two invoices are still open. The larger one is due on Friday [1], the other at the end of the month [2, 9].',
            onEvent,
          );
          const cited = sources.slice(0, 2);
          const rows = cited.map((s) => threads().find((t) => t.id === s.threadId)!);
          return { text, sources: cited, rows };
        }
        case 'catchUp': {
          const all = threads();
          const items = DEMO_CATCH_UP.filter((d) => all.some((t) => t.id === d.id));
          const rows = items.length
            ? items.map((d) => ({ ...d, thread: all.find((t) => t.id === d.id)! }))
            : CATCH_UP.map((c, i) => ({ ...c, thread: all[i] }));
          return {
            text: '',
            items: rows.map(({ thread: t, line, needs }) => ({
              accountId: t.accountId,
              threadId: t.id,
              from:
                (t.id === 'w-shelves' ? { n: 'Elin Berg' } : demo ? t.participants[0] : t.participants.at(-1))
                  ?.n ?? 'Someone',
              subject: t.subject,
              at: t.lastMessageAt,
              line,
              needs,
            })),
          };
        }
      }
    },
  };
}

export const aiControl = {
  /** Every task the interface asked for, in order. */
  tasks: () => [...tasks],
  failNext: (error: NonNullable<typeof failure>) => {
    failure = error;
  },
};
