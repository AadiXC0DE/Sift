import { create } from 'zustand';
import { ai, type AiProvider, type AiStatus } from './ipc';

const PROVIDER_NAMES: Record<AiProvider, string> = {
  chatgpt: 'ChatGPT',
  claude_code: 'Claude',
  codex: 'Codex',
  opencode: 'OpenCode',
  anthropic: 'Claude',
  openai: 'OpenAI',
  gemini: 'Gemini',
  local: 'your local model',
};

/** Asks the open conversation to summarize itself; sent by the palette. */
export const SUMMARIZE = 'sift:summarize';

interface AiState {
  status: AiStatus | null;
  /** One sentence about the last change, such as an unconfirmed sign-out. */
  notice: string | null;
  load: () => Promise<void>;
  apply: (status: AiStatus, notice?: string | null) => void;
}

export const useAi = create<AiState>((set) => ({
  status: null,
  notice: null,
  load: async () => {
    try {
      set({ status: await ai.status() });
    } catch {
      // Without a status the AI controls simply stay hidden.
    }
  },
  apply: (status, notice = null) => set({ status, notice }),
}));

export const aiName = (provider: AiProvider): string => PROVIDER_NAMES[provider];

/** The connected AI's name, or null when mail from `accountId` may not use it. */
export function useAiFor(accountId: string | undefined): string | null {
  return useAi((s) => {
    if (!s.status?.provider || !accountId) return null;
    return s.status.excludedAccounts.includes(accountId) ? null : aiName(s.status.provider);
  });
}

export const useAiConnected = (): boolean => useAi((s) => s.status?.provider != null);
