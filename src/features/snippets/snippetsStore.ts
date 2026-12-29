import { create } from 'zustand';
import { api } from '../../app/ipc/commands';
import type { Snippet } from '../../app/ipc/types';

interface State {
  snippets: Snippet[];
  loaded: boolean;
  /** Read once, or `again` when they changed behind the interface. */
  load: (again?: boolean) => Promise<void>;
  save: (snippets: Snippet[]) => Promise<void>;
}

export const useSnippets = create<State>((set, get) => ({
  snippets: [],
  loaded: false,
  load: async (again = false) => {
    if (get().loaded && !again) return;
    try {
      set({ snippets: await api.snippets_get(), loaded: true });
    } catch {
      /* stays unloaded, so the next open retries */
    }
  },
  // The backend normalizes names and refuses duplicates; what it returns is
  // what the composer completes.
  save: async (snippets) => set({ snippets: await api.snippets_set(snippets), loaded: true }),
}));

export interface SnippetContext {
  /** The first recipient, when there is one. */
  to?: { n?: string; e: string };
  myName?: string;
  now?: Date;
}

export const SNIPPET_VARIABLES = ['{first_name}', '{name}', '{my_name}', '{date}'] as const;

/** Fill in variables. One that has no value is left visible, never blanked. */
export function expandSnippet(body: string, { to, myName, now = new Date() }: SnippetContext): string {
  const name = to?.n?.trim();
  const values: Record<string, string | undefined> = {
    name,
    // "Lovelace, Ada" is how many directories write it.
    first_name: name?.includes(',') ? name.split(',')[1].trim().split(/\s+/)[0] : name?.split(/\s+/)[0],
    my_name: myName?.trim() || undefined,
    date: now.toLocaleDateString(undefined, { day: 'numeric', month: 'long', year: 'numeric' }),
  };
  return body.replace(/\{(\w+)\}/g, (whole, key: string) => values[key] || whole);
}

/** The variables that had no value, which must not be sent unseen. */
export const unfilled = (text: string): string[] => SNIPPET_VARIABLES.filter((v) => text.includes(v));

/** Best matches first: a name that starts with the text, then one containing it. */
export function matchSnippets(snippets: Snippet[], query: string): Snippet[] {
  const q = query.toLowerCase();
  return snippets
    .filter((s) => s.name.includes(q))
    .sort((a, b) => Number(b.name.startsWith(q)) - Number(a.name.startsWith(q)))
    .slice(0, 8);
}
