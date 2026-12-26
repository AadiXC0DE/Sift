import { beforeEach, describe, expect, it, vi } from 'vitest';

const calls = vi.hoisted(() => ({ outbox_list: vi.fn(), reminders_list: vi.fn() }));
vi.mock('../../app/ipc/commands', () => ({ api: { outbox_list: calls.outbox_list }, call: vi.fn() }));
vi.mock('../mail-utilities/ipc', () => ({ utilities: { reminders_list: calls.reminders_list } }));

import { useReminders } from '../reminders/remindersStore';
import { useScheduled } from './scheduledStore';

/** Answers wait until the test lets them through, in any order. */
const waiting: Record<string, () => void> = {};
const answer = (make: (ids: string[]) => unknown) => (a: { accountIds: string[] }) =>
  new Promise((resolve) => {
    waiting[a.accountIds.join()] = () => resolve(make(a.accountIds));
  });

const STORES = [
  { name: 'Send Later', store: useScheduled, shown: () => useScheduled.getState().items },
  { name: 'Reminders', store: useReminders, shown: () => useReminders.getState().rows },
] as const;

beforeEach(() => {
  const rows = (ids: string[]) => ids.map((accountId) => ({ accountId, scheduledAt: 1 }));
  calls.outbox_list.mockReset().mockImplementation(answer((ids) => ({ operations: rows(ids) })));
  calls.reminders_list.mockReset().mockImplementation(answer(rows));
});

describe.each(STORES)('$name on an account switch', ({ store, shown }) => {
  const accounts = () => shown().map((row) => row.accountId);

  it('drops an answer for the account that was left', async () => {
    const first = store.getState().refresh(['a']);
    const second = store.getState().refresh(['b']);
    waiting.b();
    await second;
    waiting.a();
    await first;
    expect(accounts()).toEqual(['b']);
  });

  it('keeps to the account on screen when something changes', async () => {
    const chosen = store.getState().refresh(['a']);
    waiting.a();
    await chosen;
    const event = store.getState().refresh();
    waiting.a();
    await event;
    expect(accounts()).toEqual(['a']);
  });
});
