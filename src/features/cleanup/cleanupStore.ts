import { toast } from 'sonner';
import { create } from 'zustand';
import { api } from '../../app/ipc/commands';
import type { GestureTarget } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { useSettings } from '../../stores/settingsStore';
import { registerUndo, undoGesture } from '../actions/dispatch';
import { utilities } from '../mail-utilities/ipc';
import { cleanup, type Outcome, type Sender } from './ipc';

/** Requests at a time: quick, without being a burst. */
const AT_ONCE = 4;

export type Section = 'main' | 'needed' | 'left';
/** `opened`: the user went to finish it, and Sift cannot see whether it worked. */
export type Result = (Outcome & { opened?: boolean }) | { state: 'waiting' } | { state: 'working' };
export type Archived = { messages: number } | { error: string };

interface CleanupState {
  /** The accounts the rows are for. */
  scope: string;
  rows: Sender[] | null;
  error: string | null;
  /** Where each row stands. It is set once, so nothing moves under the pointer. */
  sections: Record<string, Section>;
  results: Record<string, Result>;
  archived: Record<string, Archived>;
  selected: ReadonlySet<string>;
  run: { done: number; total: number; stop: boolean } | null;
  /** What the last run did, in a sentence. */
  summary: string;
  archiving: boolean;
}

export const useCleanup = create<CleanupState>(() => ({
  scope: '',
  rows: null,
  error: null,
  sections: {},
  results: {},
  archived: {},
  selected: new Set<string>(),
  run: null,
  summary: '',
  archiving: false,
}));
const { getState: get, setState: set } = useCleanup;

export const idOf = (s: Pick<Sender, 'accountId' | 'key'>): string => `${s.accountId}/${s.key}`;

const sectionOf = (s: Sender): Section => (s.unsubscribedAt ? 'left' : s.needed ? 'needed' : 'main');

/** Can Unsubscribe do anything for this row now? */
export function canUnsubscribe(s: Sender, result?: Result): boolean {
  return !!s.messageId && (!s.unsubscribedAt || s.stillWrites) && (!result || result.state === 'failed');
}

/** The rows from top to bottom: what still writes leads the ones that were left. */
export function inOrder(rows: Sender[], sections: Record<string, Section>): Sender[] {
  const of = (section: Section) => rows.filter((s) => (sections[idOf(s)] ?? 'main') === section);
  return [...of('main'), ...of('needed'), ...of('left')];
}

/** `7 unsubscribed. 2 to finish on their website. 1 failed.` */
export function summarize(outcomes: Outcome[]): string {
  const n = (state: Outcome['state']) => outcomes.filter((o) => o.state === state).length;
  const [done, website, email, failed] = [n('done'), n('website'), n('email'), n('failed')];
  return [
    done && `${done} unsubscribed.`,
    website && `${website} to finish on ${website === 1 ? 'its' : 'their'} website.`,
    email && `${email} to finish by email.`,
    failed && `${failed} failed.`,
  ]
    .filter(Boolean)
    .join(' ');
}

/** Open the view: a fresh order, and what is still unfinished from before. */
export async function open(accountIds: string[]): Promise<void> {
  const scope = accountIds.join();
  const before = get();
  const same = before.scope === scope;
  if (same && before.run) return;
  const unfinished = Object.entries(before.results).filter(([, r]) => r.state !== 'done');
  set({
    scope,
    results: same ? Object.fromEntries(unfinished) : {},
    archived: {},
    selected: new Set(),
    summary: '',
    error: null,
    ...(same ? {} : { rows: null, sections: {}, run: null }),
  });
  try {
    const rows = await cleanup.list(accountIds);
    if (get().scope !== scope) return;
    const sections = Object.fromEntries(rows.map((s) => [idOf(s), sectionOf(s)]));
    rows.sort((a, b) => Number(b.stillWrites) - Number(a.stillWrites));
    set({ rows, sections });
  } catch (e) {
    if (get().scope === scope) set({ error: readSiftError(e).message });
  }
}

/** New numbers for the same rows, after mail came in or something was undone. */
export async function refresh(): Promise<void> {
  const { scope, rows: before } = get();
  if (!before) return;
  const fresh = await cleanup.list(scope.split(',')).catch(() => null);
  if (!fresh || get().scope !== scope) return;
  const next = new Map(fresh.map((s) => [idOf(s), s]));
  // Rows may have changed while the count ran; only their order is kept.
  const rows = get().rows ?? before;
  const known = new Set(rows.map(idOf));
  const added = fresh.filter((s) => !known.has(idOf(s)));
  set((s) => ({
    rows: [...rows.flatMap((row) => next.get(idOf(row)) ?? []), ...added],
    sections: { ...Object.fromEntries(added.map((row) => [idOf(row), sectionOf(row)])), ...s.sections },
    selected: new Set([...s.selected].filter((id) => next.has(id))),
  }));
}

function patchRow(id: string, patch: Partial<Sender>): void {
  set((s) => ({ rows: s.rows?.map((r) => (idOf(r) === id ? { ...r, ...patch } : r)) ?? null }));
}

function setResult(id: string, result: Result | null): void {
  set((s) => {
    const results = { ...s.results };
    if (result) results[id] = result;
    else delete results[id];
    return { results };
  });
}

/** Leave these lists, a few at a time. Nothing is opened. */
export async function unsubscribe(rows: Sender[]): Promise<void> {
  if (get().run) return;
  const queue = rows.filter((s) => canUnsubscribe(s, get().results[idOf(s)]));
  if (!queue.length) return;
  const scope = get().scope;
  const waiting = Object.fromEntries(queue.map((s): [string, Result] => [idOf(s), { state: 'waiting' }]));
  set((s) => ({
    results: { ...s.results, ...waiting },
    run: { done: 0, total: queue.length, stop: false },
    summary: '',
  }));
  const outcomes: Outcome[] = [];
  // Another account's rows may be on screen by the time an answer comes in.
  const here = () => get().scope === scope;
  const work = async () => {
    for (let s = queue.shift(); s && here(); s = queue.shift()) {
      const id = idOf(s);
      if (get().run?.stop) {
        setResult(id, null);
        continue;
      }
      setResult(id, { state: 'working' });
      const outcome = await cleanup
        .unsubscribe(s.accountId, s.messageId!)
        .catch((e): Outcome => ({ state: 'failed', detail: readSiftError(e).message, retry: true }));
      outcomes.push(outcome);
      if (!here()) return;
      if (outcome.state === 'done') patchRow(id, { unsubscribedAt: Date.now(), stillWrites: false });
      setResult(id, outcome);
      set((now) => ({ run: now.run && { ...now.run, done: now.run.done + 1 } }));
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, work));
  if (here()) set({ run: null, summary: summarize(outcomes) });
}

export function stop(): void {
  set((s) => ({ run: s.run && { ...s.run, stop: true } }));
}

/** The user went to the website, or to write the email. */
export function markOpened(id: string): void {
  const result = get().results[id];
  if (result?.state === 'website' || result?.state === 'email') setResult(id, { ...result, opened: true });
}

/** The user says that it worked. */
export async function markUnsubscribed(s: Sender): Promise<void> {
  if (!s.messageId) return;
  const [id, messageId, before] = [idOf(s), s.messageId, get().results[idOf(s)]];
  const takeBack = async () => {
    await cleanup.mark(s.accountId, messageId, false);
    setResult(id, before ?? null);
    patchRow(id, { unsubscribedAt: s.unsubscribedAt, stillWrites: s.stillWrites });
  };
  try {
    await cleanup.mark(s.accountId, messageId, true);
    setResult(id, { state: 'done' });
    patchRow(id, { unsubscribedAt: Date.now(), stillWrites: false });
    toast('Marked as unsubscribed', {
      action: { label: 'Undo', onClick: () => void takeBack().catch(report) },
    });
  } catch (e) {
    report(e);
  }
}

const report = (e: unknown) => void toast.error(readSiftError(e).message);

/** Archive what is in the inbox from these senders, as one gesture. */
export async function archive(rows: Sender[]): Promise<void> {
  const senders = rows.filter((s) => s.inbox > 0).map(({ accountId, key }) => ({ accountId, key }));
  if (!senders.length || get().archiving) return;
  set({ archiving: true });
  try {
    const found = await cleanup.inbox(senders);
    const targets: GestureTarget[] = found.flatMap((f) =>
      f.threadIds.map((threadId) => ({ accountId: f.accountId, threadId })),
    );
    if (!targets.length) return void refresh();
    const { gestureId, failures } = await api.threads_action({
      gestureId: null,
      targets,
      action: { kind: 'archive' },
    });
    const failed = new Map((failures ?? []).map((f) => [f.accountId, f.message]));
    const archived = found.map((f): [string, Archived] => {
      const error = failed.get(f.accountId);
      return [idOf(f), error == null ? { messages: f.messages } : { error }];
    });
    set((s) => ({ archived: { ...s.archived, ...Object.fromEntries(archived) } }));
    let total = 0;
    for (const f of found) {
      if (failed.has(f.accountId)) continue;
      total += f.messages;
      patchRow(idOf(f), { inbox: 0 });
    }
    if (!total) return;
    const label = `${total} ${total === 1 ? 'message' : 'messages'} archived`;
    registerUndo(gestureId, label);
    toast(label, {
      action: { label: 'Undo (z)', onClick: () => void undoGesture(gestureId) },
      duration: useSettings.getState().settings.undoToastDuration * 1000 || 8000,
    });
  } catch (e) {
    report(e);
  } finally {
    set({ archiving: false });
  }
}

/** For a sender that keeps writing: a rule that archives what comes next. */
export async function archiveFromNowOn(s: Sender): Promise<void> {
  if (!s.messageId) return;
  const id = idOf(s);
  try {
    const { rule, before } = await cleanup.archiveFromNowOn(s.accountId, s.messageId);
    patchRow(id, { archivedByRule: true });
    const takeBack = async () => {
      if (before) await utilities.rules_upsert({ rule: before });
      else await utilities.rules_delete({ accountId: s.accountId, ruleId: rule.id });
      patchRow(id, { archivedByRule: before?.enabled ?? false });
    };
    toast('New mail from this sender will be archived', {
      description: 'It is a rule. You can change it in Settings.',
      action: { label: 'Undo', onClick: () => void takeBack().catch(report) },
    });
  } catch (e) {
    report(e);
  }
}

export function select(ids: string[], on: boolean): void {
  set((s) => {
    const selected = new Set(s.selected);
    for (const id of ids) {
      if (on) selected.add(id);
      else selected.delete(id);
    }
    return { selected };
  });
}
