import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Outcome, Sender } from './ipc';

const ipc = vi.hoisted(() => ({ list: vi.fn(), unsubscribe: vi.fn(), inbox: vi.fn() }));
vi.mock('./ipc', () => ({ cleanup: ipc }));
vi.mock('../../app/ipc/commands', () => ({ api: {}, call: vi.fn() }));

import {
  canUnsubscribe,
  idOf,
  open,
  refresh,
  stop,
  summarize,
  unsubscribe,
  useCleanup,
} from './cleanupStore';

const sender = (key: string, more: Partial<Sender> = {}): Sender => ({
  accountId: 'a',
  key,
  name: key,
  address: key,
  isList: false,
  received: 5,
  read: 0,
  inbox: 1,
  lastAt: 1,
  messageId: `m-${key}`,
  needed: false,
  unsubscribedAt: null,
  stillWrites: false,
  archivedByRule: false,
  ...more,
});
const keys = () => useCleanup.getState().rows?.map((s) => s.key);

beforeEach(() => {
  vi.clearAllMocks();
  useCleanup.setState(useCleanup.getInitialState(), true);
});

describe('clean up', () => {
  it('says what a run did without rounding it up', () => {
    const outcomes: Outcome[] = [
      { state: 'done' },
      { state: 'website', url: 'https://a.example' },
      { state: 'failed', detail: 'x', retry: true },
    ];
    expect(summarize(outcomes)).toBe('1 unsubscribed. 1 to finish on its website. 1 failed.');
    expect(summarize([])).toBe('');
  });

  it('offers Unsubscribe again only to a sender that still writes', () => {
    expect(canUnsubscribe(sender('a'))).toBe(true);
    expect(canUnsubscribe(sender('a', { unsubscribedAt: 1 }))).toBe(false);
    expect(canUnsubscribe(sender('a', { unsubscribedAt: 1, stillWrites: true }))).toBe(true);
    expect(canUnsubscribe(sender('a', { messageId: null }))).toBe(false);
    expect(canUnsubscribe(sender('a'), { state: 'website', url: 'https://a.example' })).toBe(false);
  });

  it('keeps every row where it is when the numbers change', async () => {
    ipc.list.mockResolvedValueOnce([sender('a'), sender('b'), sender('c')]);
    await open(['a']);
    ipc.list.mockResolvedValueOnce([
      sender('new'),
      sender('c'),
      sender('a', { inbox: 9, unsubscribedAt: 1 }),
    ]);
    await refresh();
    expect(keys()).toEqual(['a', 'c', 'new']);
    expect(useCleanup.getState().rows?.[0].inbox).toBe(9);
    expect(useCleanup.getState().sections['a/a']).toBe('main');
  });

  it('leaves four at a time, goes on after a failure, and stops when told', async () => {
    const all = Array.from({ length: 7 }, (_, i) => sender(`s${i}`));
    ipc.list.mockResolvedValue(all);
    await open(['a']);
    const answers: ((o: Outcome) => void)[] = [];
    ipc.unsubscribe.mockImplementation(() => new Promise((resolve) => answers.push(resolve)));
    const run = unsubscribe(all);
    await vi.waitFor(() => expect(answers).toHaveLength(4));
    answers[0]({ state: 'failed', detail: 'x', retry: true });
    await vi.waitFor(() => expect(answers).toHaveLength(5));
    stop();
    for (const answer of answers.slice(1)) answer({ state: 'done' });
    await run;
    const { results, summary, run: running } = useCleanup.getState();
    expect(ipc.unsubscribe).toHaveBeenCalledTimes(5);
    expect(running).toBeNull();
    expect(summary).toBe('4 unsubscribed. 1 failed.');
    // Those that were not asked are as they were.
    expect(results[idOf(all[6])]).toBeUndefined();
  });

  it('drops an answer that arrives after another account was chosen', async () => {
    ipc.list.mockResolvedValue([sender('a')]);
    await open(['a']);
    let answer: (o: Outcome) => void = () => {};
    ipc.unsubscribe.mockImplementation(() => new Promise((resolve) => (answer = resolve)));
    const run = unsubscribe([sender('a')]);
    ipc.list.mockResolvedValue([sender('z', { accountId: 'b' })]);
    await open(['b']);
    answer({ state: 'done' });
    await run;
    expect(useCleanup.getState().results).toEqual({});
    expect(keys()).toEqual(['z']);
  });
});
