/** A stand-in for the AI commands: fixed answers, streamed a word at a time. */
import type { ThreadRow } from '../../src/app/ipc/types';
import type { AiConnection, AiEvent, AiOutput, AiStatus, AiTask } from '../../src/features/ai/ipc';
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
    await pause(12);
  }
  return text;
}

const SUMMARY = `Priya needs a decision on the venue before Friday. Everyone agrees on the date, and the budget went up once.
- The offsite is on 14 May in Lisbon
- The budget is now €12,000, up from €10,000
* Confirm the venue by Friday
* Send Priya the guest list`;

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
          const sources = threads()
            .slice(0, 3)
            .map((t, i) => ({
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
            'Two invoices are still open. The larger one is due on Friday [1], the other at the end of the month [2, 9].',
            onEvent,
          );
          return { text, sources: sources.slice(0, 2) };
        }
        case 'catchUp': {
          const needs = ['reply', 'reply', 'action', 'nothing', 'nothing'] as const;
          const lines = [
            'Asks whether Friday at three still works for the review',
            'Needs the guest list before the venue can be booked',
            'The lease is ready to sign and expires on Monday',
            'The deploy went out and all checks passed',
            'Shared photos from the weekend',
          ];
          return {
            text: '',
            items: threads()
              .slice(0, 5)
              .map((t, i) => ({
                accountId: t.accountId,
                threadId: t.id,
                from: t.participants[0]?.n ?? 'Someone',
                subject: t.subject,
                at: t.lastMessageAt,
                line: lines[i],
                needs: needs[i],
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
