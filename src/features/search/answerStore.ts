import { create } from 'zustand';
import { readSiftError, type SiftError } from '../../lib/siftError';
import { useAccounts } from '../../stores/accountsStore';
import { startAnswer, useSearch } from '../../stores/searchStore';
import { useView } from '../../stores/viewStore';
import { useAi } from '../ai/aiStore';
import { ai, type AiSource, type Ledger } from '../ai/ipc';

interface Answered {
  question: string;
  answer: string;
  /** Who answered, and whose mail the answer was made from. */
  provider: string;
  accountIds: string[];
}

interface AnswerState {
  question: string;
  state: 'idle' | 'running' | 'done' | 'failed';
  text: string;
  searches: string[];
  /** While running: everything that was read. When done: what is cited. */
  sources: AiSource[];
  /** For a question that every matching message has a part in. */
  ledger: Ledger | null;
  reading: { done: number; total: number } | null;
  error: SiftError | null;
  /** Newest first. Kept while Sift runs, never written to disk. */
  earlier: Answered[];
}

const NONE = {
  question: '',
  state: 'idle' as const,
  text: '',
  searches: [],
  sources: [],
  ledger: null,
  reading: null,
  error: null,
};

export const useAnswer = create<AnswerState>(() => ({ ...NONE, earlier: [] }));

const WORDS =
  'who|whom|whose|what|when|where|which|why|how|did|does|do|is|are|was|were|has|have|can|should|will';
const QUESTION = new RegExp(`^(?:${WORDS})\\s+\\S+\\s+\\S`, 'i');

/** Words to look up, or something to be answered? Operators are always a search. */
export const isQuestion = (text: string): boolean => {
  const q = text.trim();
  return !/\b[a-z]+:\S/i.test(q) && (/\S\s+\S.*\?$/.test(q) || QUESTION.test(q));
};

let running: string | null = null;
const cancel = () => {
  if (running) void ai.cancel(running).catch(() => {});
  running = null;
};

/** Answer a question in the mail list, above the conversations it came from. */
export async function askMail(question: string): Promise<void> {
  const asked = question.trim();
  const status = useAi.getState().status;
  if (!asked || !status?.provider) return;
  cancel();
  // Before the id: entering the search looks like leaving the last question.
  const generation = startAnswer(asked);
  const id = crypto.randomUUID();
  running = id;
  useAnswer.setState({ ...NONE, question: asked, state: 'running' });
  const { accountScope } = useView.getState();
  const accountIds = accountScope === 'all' ? useAccounts.getState().includedIds() : [accountScope];
  const provider = `${status.provider} ${status.baseUrl}`;
  const allowed = accountIds.filter((a) => !status.excludedAccounts.includes(a));
  // An answer repeats mail. It is only shown to the same AI again, and not
  // once one of its accounts is off limits.
  const earlier = useAnswer
    .getState()
    .earlier.filter((a) => a.provider === provider && a.accountIds.every((one) => allowed.includes(one)))
    .slice(0, 3)
    .reverse()
    .map((a) => ({ question: a.question, answer: a.answer }));
  try {
    const output = await ai.run(id, { kind: 'ask', accountIds, question: asked, earlier }, (event) => {
      if (running !== id) return;
      if (event.kind === 'text') useAnswer.setState((s) => ({ text: s.text + event.delta }));
      else if (event.kind === 'searching') useAnswer.setState({ searches: event.searches });
      else if (event.kind === 'reading') useAnswer.setState({ reading: event });
      else useAnswer.setState({ sources: event.sources });
    });
    if (running !== id) return;
    running = null;
    useAnswer.setState((s) => ({
      state: 'done',
      text: output.text,
      sources: output.sources ?? [],
      ledger: output.ledger ?? null,
      earlier: [{ question: asked, answer: output.text, provider, accountIds: allowed }, ...s.earlier].slice(
        0,
        10,
      ),
    }));
    useSearch.getState().succeed(generation, output.rows ?? []);
  } catch (e) {
    if (running !== id) return;
    running = null;
    useAnswer.setState({ state: 'failed', error: readSiftError(e) });
    useSearch.getState().succeed(generation, []);
  }
}

// Searching for something else, or leaving, also stops the question.
useSearch.subscribe((s) => {
  if (s.scope === 'answer') return;
  cancel();
  if (useAnswer.getState().state !== 'idle') useAnswer.setState(NONE);
});
