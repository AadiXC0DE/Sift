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
  const rows = (ids: string[]) =>
    ids.map((accountId) => ({ accountId, scheduledAt: 3_600_000, createdAt: 0 }));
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

it('leaves out mail that only waits for an undo or for another try', async () => {
  const send = { accountId: 'a', createdAt: 1000 };
  calls.outbox_list.mockResolvedValue({
    operations: [
      { ...send, opId: 1, scheduledAt: 11_000 },
      { ...send, opId: 2, scheduledAt: 900_000, retryAt: 900_000 },
      { ...send, opId: 3, scheduledAt: 900_000 },
    ],
  });
  await useScheduled.getState().refresh(['a']);
  expect(useScheduled.getState().items.map((op) => op.opId)).toEqual([3]);
});
