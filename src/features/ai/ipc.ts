import { Channel } from '@tauri-apps/api/core';
import { call } from '../../app/ipc/commands';

/** Mirrors `src-tauri/src/ai` and `commands/ai.rs`; the design is in docs/ai.md. */
export type AiProvider = 'chatgpt' | 'claude_code' | 'anthropic' | 'openai' | 'gemini' | 'local';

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
  hasClaudeCode: boolean;
  /** The ChatGPT account used last, offered again after signing out. */
  chatgptAccount: string;
}

export interface AiModel {
  id: string;
  name: string;
}

export interface AiConnection {
  provider: AiProvider;
  apiKey?: string;
  baseUrl?: string;
  anotherAccount?: boolean;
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
      threadId?: string;
      to: string[];
      subject: string;
      wish: string;
      currentText: string;
    }
  | { kind: 'rewrite'; accountId: string; text: string; change: string }
  | { kind: 'ask'; accountIds: string[]; question: string; earlier: Exchange[] }
  | { kind: 'catchUp'; accountIds: string[] };

/** A message an answer points to as `[n]`. */
export interface AiSource {
  n: number;
  accountId: string;
  threadId: string;
  messageId: string;
  from: string;
  subject: string;
  at: number;
}

export interface CatchUpItem {
  accountId: string;
  threadId: string;
  from: string;
  subject: string;
  at: number;
  line: string;
  needs: 'reply' | 'action' | 'nothing';
}

export type AiEvent =
  | { kind: 'text'; delta: string }
  | { kind: 'searching'; searches: string[] }
  | { kind: 'sources'; sources: AiSource[] };

export interface AiOutput {
  text: string;
  sources?: AiSource[];
  items?: CatchUpItem[];
}

export const ai = {
  status: () => call<AiStatus>('ai_status'),
  connect: (id: string, connection: AiConnection) => call<AiStatus>('ai_connect', { id, connection }),
  disconnect: () => call<{ status: AiStatus; confirmed: boolean }>('ai_disconnect'),
  models: () => call<AiModel[]>('ai_models'),
  update: (preferences: Partial<Pick<AiStatus, 'model' | 'style' | 'excludedAccounts'>>) =>
    call<AiStatus>('ai_update', { preferences }),
  run: (id: string, task: AiTask, onEvent: (event: AiEvent) => void) => {
    const channel = new Channel<AiEvent>();
    channel.onmessage = onEvent;
    return call<AiOutput>('ai_run', { id, task, onEvent: channel });
  },
  cancel: (id: string) => call<void>('ai_cancel', { id }),
};
