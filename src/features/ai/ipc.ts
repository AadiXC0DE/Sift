import { Channel } from '@tauri-apps/api/core';
import { call } from '../../app/ipc/commands';
import type { ThreadRef, ThreadRow } from '../../app/ipc/types';
import type { RuleActionKind, RuleCondition } from '../mail-utilities/ipc';

/** Mirrors `src-tauri/src/ai` and `commands/ai.rs`; the design is in docs/ai.md. */
export type AiProvider =
  'chatgpt' | 'claude_code' | 'codex' | 'opencode' | 'anthropic' | 'openai' | 'gemini' | 'local';

export interface AiStatus {
  provider: AiProvider | null;
  model: string;
  baseUrl: string;
  /** The connected account, when the provider has one. */
  account: string;
  /** How the user says they write. */
  style: string;
  /** Mail accounts whose messages are never sent to a model. */
  excludedAccounts: string[];
  /** Prepare new mail from people: a line for the list, and replies. */
  prepareInbox: boolean;
  /** Messages a day that may be prepared. */
  prepareLimit: number;
  /** Offer the next words while the user writes. */
  complete: boolean;
  /** Write to people who haven't answered. */
  followUps: boolean;
  /** Keep in sight what the user said they would do. */
  promises: boolean;
  /** Learn from what the user changes in texts written for them. */
  learn: boolean;
  /** The user has yet to say what this AI may do by itself. */
  needsSetup: boolean;
  /** Whose AI may read new mail for the rules that need one. */
  rulesWith?: AiProvider | null;
  prepared: {
    /** Messages prepared today. */
    used: number;
    /** Why nothing is prepared at the moment. */
    paused: string | null;
  };
  hasClaudeCode: boolean;
  hasCodex: boolean;
  hasOpencode: boolean;
  /** ChatGPT accounts used before, the last one first. */
  chatgptAccounts: string[];
  /** Whether the local model's address really is on this computer. */
  onThisComputer: boolean;
}

export interface AiModel {
  id: string;
  name: string;
}

export interface AiConnection {
  provider: AiProvider;
  apiKey?: string;
  baseUrl?: string;
  /** ChatGPT: the last account unless told otherwise. */
  account?: 'last' | 'new' | { known: string };
}

export interface Exchange {
  question: string;
  answer: string;
}

export type AiTask =
  | { kind: 'summary'; accountId: string; threadId: string }
  | {
      kind: 'draft';
      accountId: string;
      threadAccountId?: string;
      threadId?: string;
      to: string[];
      subject: string;
      wish: string;
      currentText: string;
    }
  | { kind: 'act'; accountIds: string[]; wish: string; reading: boolean }
  | { kind: 'replies'; accountId: string; threadId: string }
  | {
      kind: 'continue';
      accountId: string;
      threadAccountId?: string;
      threadId?: string;
      to: string[];
      subject: string;
      currentText: string;
      /** A pause asked for it: a few words, from the quickest model. */
      brief?: boolean;
    }
  | { kind: 'rewrite'; accountId: string; text: string; change: string }
  | { kind: 'ask'; accountIds: string[]; question: string; earlier: Exchange[] }
  | { kind: 'catchUp'; accountIds: string[] }
  | { kind: 'style'; accountIds: string[] }
  | { kind: 'translate'; accountId: string; messageId: string; language: string }
  | { kind: 'rule'; wish: string; labels: string[] }
  | {
      kind: 'prepare';
      accountIds: string[];
      event: { calendarId: string; uid: string; start: number; timezone: string };
    }
  | { kind: 'openWith'; accountIds: string[]; email: string }
  | { kind: 'noteIdeas'; accountIds: string[]; email: string };

/** A message, or a file in one, that an answer points to as `[n]`. */
export interface AiSource {
  n: number;
  accountId: string;
  threadId: string;
  messageId: string;
  from: string;
  subject: string;
  at: number;
  /** The attachment it is, when it is not the message itself. */
  file?: string;
}

/** Words in a text to send that are from other mail. */
export interface AiFact {
  /** As they stand in the text. */
  text: string;
  /** Every number in it is in that mail. */
  sure: boolean;
  /** What that mail says. */
  said: string;
  source: AiSource;
}

/** How the user writes, learned from what they change. */
export interface Lesson {
  id: number;
  text: string;
  seen: boolean;
}

export interface CatchUpItem {
  accountId: string;
  threadId: string;
  from: string;
  subject: string;
  at: number;
  line: string;
  needs: 'reply' | 'action' | 'followUp' | 'nothing';
}

/** A mail rule to look at and save; `label` is a name, not an id, and may be a new one. */
export interface RuleIdea {
  name: string;
  match: 'all' | 'any';
  conditions: RuleCondition[];
  actions: { kind: RuleActionKind; label: string; value: string }[];
}

export type AiEvent =
  | { kind: 'text'; delta: string }
  | { kind: 'searching'; searches: string[] }
  | { kind: 'sources'; sources: AiSource[] }
  | { kind: 'reading'; done: number; total: number };

/** One way to answer: what it does, and the whole message. */
export interface ReplyIdea {
  label: string;
  text: string;
  facts?: AiFact[];
}

export interface AiStep {
  what: 'archive' | 'trash' | 'spam' | 'markRead' | 'markUnread' | 'star' | 'unstar' | 'label' | 'snooze';
  label: string;
  until: number | null;
}

/** What a sentence means. `open` is about the conversation being read. */
export type AiPlan =
  | {
      kind: 'act';
      open: boolean;
      steps: AiStep[];
      search: string;
      targets: ThreadRef[];
      rows: ThreadRow[];
      more: boolean;
    }
  | { kind: 'write'; open: boolean; to: string; subject: string; say: string }
  | { kind: 'find'; search: string }
  /** It is about mail that is still to come. */
  | { kind: 'rule' }
  | { kind: 'answer' };

/** One thing in the list a question about many messages became. */
export interface LedgerLine {
  what: string;
  who: string;
  /** `YYYY-MM-DD` */
  day: string;
  /** In hundredths. */
  amount?: number;
  currency?: string;
  /** The amount stands in the message like that. */
  sure: boolean;
  source: AiSource;
  /** Other messages about the same thing, not counted again. */
  also?: AiSource[];
  /** Why it is probably not meant. */
  out?: string;
}

export interface Ledger {
  title: string;
  lines: LedgerLine[];
  sum: boolean;
  /** Messages read for it. */
  read: number;
  more: boolean;
}

export interface AiOutput {
  text: string;
  ledger?: Ledger;
  plan?: AiPlan;
  /** For an answer: the conversations it came from. */
  rows?: ThreadRow[];
  replies?: ReplyIdea[];
  facts?: AiFact[];
  sources?: AiSource[];
  items?: CatchUpItem[];
  rule?: RuleIdea;
}

export interface McpStatus {
  allowed: boolean;
  program: string;
  lastUse: { app: string; at: number } | null;
}

export const mcp = {
  status: () => call<McpStatus>('mcp_status'),
  allow: (on: boolean) => call<McpStatus>('mcp_allow', { on }),
};

export const ai = {
  status: () => call<AiStatus>('ai_status'),
  connect: (id: string, connection: AiConnection) => call<AiStatus>('ai_connect', { id, connection }),
  disconnect: () => call<{ status: AiStatus; confirmed: boolean }>('ai_disconnect'),
  models: () => call<AiModel[]>('ai_models'),
  update: (
    preferences: Partial<
      Pick<
        AiStatus,
        | 'model'
        | 'style'
        | 'excludedAccounts'
        | 'prepareInbox'
        | 'prepareLimit'
        | 'complete'
        | 'followUps'
        | 'promises'
        | 'learn'
      > & { setUp: true }
    >,
  ) => call<AiStatus>('ai_update', { preferences }),
  run: (id: string, task: AiTask, onEvent: (event: AiEvent) => void) => {
    const channel = new Channel<AiEvent>();
    channel.onmessage = onEvent;
    return call<AiOutput>('ai_run', { id, task, onEvent: channel });
  },
  cancel: (id: string) => call<void>('ai_cancel', { id }),
  /** The user sent a text the AI had written, as it is now. */
  draftSent: (accountId: string, written: string, sent: string) =>
    call<void>('ai_draft_sent', { accountId, written, sent }),
};

export const lessons = {
  list: () => call<Lesson[]>('lessons_list'),
  /** Without an id it is a new one; an empty text takes it out. */
  put: (id: number | null, text: string) => call<Lesson[]>('lessons_put', { id, text }),
  seen: () => call<void>('lessons_seen'),
};
