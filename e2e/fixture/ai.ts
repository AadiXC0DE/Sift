/** A stand-in for the AI commands: fixed answers, streamed a word at a time. */
import type { ThreadRow } from '../../src/app/ipc/types';
import type {
  AiConnection,
  CatchUpItem,
  AiEvent,
  AiOutput,
  AiStatus,
  AiTask,
} from '../../src/features/ai/ipc';
import type { Channel } from './tauri-core';

const params = new URLSearchParams(window.location.search);

let status: AiStatus = {
  provider: params.has('ai') ? 'chatgpt' : null,
  model: params.has('ai') ? 'gpt-main' : '',
  baseUrl: '',
  account: params.has('ai') ? 'ada@example.com' : '',
  style: '',
  excludedAccounts: [],
  hasClaudeCode: true,
  chatgptAccount: params.has('ai') ? 'ada@example.com' : '',
};
let failure: { code: string; message: string; retryable: boolean } | null = null;
const cancelled = new Set<string>();
const tasks: AiTask[] = [];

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

type Line = Pick<CatchUpItem, 'line' | 'needs'>;

const CATCH_UP: Line[] = [
  { needs: 'reply', line: 'Asks whether Friday at three still works for the review' },
  { needs: 'reply', line: 'Needs the guest list before the venue can be booked' },
  { needs: 'action', line: 'The lease is ready to sign and expires on Monday' },
  { needs: 'nothing', line: 'The deploy went out and all checks passed' },
  { needs: 'nothing', line: 'Shared photos from the weekend' },
];

/** What Claude wrote about the demo mailbox, shortened. */
const DEMO_CATCH_UP: (Line & { id: string })[] = [
  {
    id: 'w-offsite',
    needs: 'reply',
    line: 'Offsite now costs €12,000; needs your approval and guest list before Friday',
  },
  {
    id: 'w-review',
    needs: 'reply',
    line: 'Three notes on the booking screens, and is Thursday at three still good?',
  },
  { id: 'h-mum', needs: 'reply', line: 'Lunch on Sunday at one; your brother is in town' },
  {
    id: 'w-contract',
    needs: 'action',
    line: 'Signed the second phase contract; wants it countersigned this week',
  },
];

export function aiCommands(threads: () => ThreadRow[]) {
  return {
    ai_status: () => status,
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
      status = { ...status, ...(args.preferences as Partial<AiStatus>) };
      return status;
    },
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
          return { text: await write(id, SUMMARY, onEvent) };
        case 'draft':
          return {
            text: await write(id, 'Hi,\n\nFriday works for me. I can be there at [time].\n\nThanks', onEvent),
          };
        case 'rewrite':
          return { text: await write(id, 'Friday works.', onEvent) };
        case 'ask': {
          onEvent.onmessage({ kind: 'searching', searches: ['invoice', 'subject:receipt'] });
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
          onEvent.onmessage({ kind: 'sources', sources });
          const text = await write(
            id,
            contract
              ? 'The contract for Brightline’s second phase. Jonas sent the signed copy and wants yours back this week, so finance can release the first payment [1].'
              : 'Two invoices are still open. The larger one is due on Friday [1], the other at the end of the month [2, 9].',
            onEvent,
          );
          return { text, sources: sources.slice(0, 2) };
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
              from: t.participants.at(-1)?.n ?? 'Someone',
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
