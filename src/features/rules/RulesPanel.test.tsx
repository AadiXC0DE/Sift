import React from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { Label } from '../../app/ipc/types';
import type { AiStatus } from '../ai/ipc';
import type { MailRule, MailRuleInput } from '../mail-utilities/ipc';
import type { RulesStatus } from './ipc';

const mocks = vi.hoisted(() => ({ call: vi.fn(), made: vi.fn() }));
vi.mock('../../app/ipc/events', () => ({ on: async () => () => {} }));
vi.mock('../../app/ipc/commands', () => ({
  api: {
    labels_list: async (accountId: string) => [label(accountId, 'l1', 'Work')],
    labels_create: mocks.made,
  },
  call: mocks.call,
}));

import { useAi } from '../ai/aiStore';
import { RulesPanel } from './RulesPanel';

const label = (account_id: string, id: string, name: string): Label => ({
  account_id,
  id,
  name,
  kind: 'user',
  visible: true,
  unread_count: 0,
  total_count: 0,
  sort_order: 0,
  depth: 0,
});
const rule = (id: string, over: Partial<MailRule> = {}): MailRule => ({
  id,
  accountId: 'a1',
  name: 'VIP senders',
  enabled: true,
  match: 'all',
  conditions: [{ field: 'sender', op: 'is', value: 'boss@example.com' }],
  actions: [{ kind: 'addLabel', labelId: 'l1' }],
  sortOrder: 0,
  revision: 7,
  lastError: null,
  ...over,
});
const about = { field: 'about', op: 'means', value: 'an unpaid bill' } as const;

let store: MailRule[];
let status: RulesStatus;
interface Saved {
  rule: MailRuleInput;
  expectedRevision?: number;
  agree: boolean;
}
const saved = (): Saved[] =>
  mocks.call.mock.calls.filter(([cmd]) => cmd === 'rules_upsert').map(([, args]) => args as Saved);
const connect = (over: Partial<AiStatus>) =>
  useAi.setState({ status: { provider: 'claude_code', excludedAccounts: [], ...over } as AiStatus });

beforeEach(() => {
  cleanup();
  mocks.call.mockReset();
  mocks.made.mockReset();
  mocks.made.mockImplementation(async (accountId: string, name: string) => label(accountId, 'made', name));
  store = [rule('r1')];
  status = { used: 3, limit: 500, paused: null, with: 'claude_code', agreed: true };
  useAi.setState({ status: null });
  mocks.call.mockImplementation(async (cmd: string, args: Record<string, unknown>) => {
    switch (cmd) {
      case 'rules_list':
        return store.filter((r) => r.accountId === args.accountId);
      case 'rules_upsert': {
        const input = args.rule as MailRuleInput;
        const next = rule(input.id ?? 'new', { ...input, id: input.id ?? 'new' });
        store = [...store.filter((r) => r.id !== next.id), next];
        return next;
      }
      case 'rules_delete':
        store = store.filter((r) => r.id !== args.ruleId);
        return undefined;
      case 'rules_order':
        return store;
      case 'rules_did':
        return { r1: 14 };
      case 'rules_status':
        return status;
      case 'ai_status':
        return useAi.getState().status;
      default:
        throw new Error(`unexpected command ${cmd}`);
    }
  });
});

/** As the app mounts it, with the rules there. */
async function open(accountIds = ['a1']) {
  const user = userEvent.setup();
  render(
    <React.StrictMode>
      <RulesPanel accountIds={accountIds} accountNames={{ a1: 'me@example.com', a2: 'you@example.com' }} />
    </React.StrictMode>,
  );
  await screen.findByRole('button', { name: 'New rule' });
  if (store.length) await screen.findByRole('switch', { name: `${store[0].name} is on` });
  return user;
}

describe('Settings → Rules', () => {
  it('lists each rule as a sentence, with what it did', async () => {
    await open();
    expect(
      await screen.findByText(/^From the address boss@example.com: add the label Work\.$/),
    ).toBeVisible();
    expect(screen.getByRole('button', { name: 'What VIP senders did' })).toHaveTextContent(
      'Did 14 things this week',
    );
  });

  it('sends back what is stored when a rule is turned off', async () => {
    const user = await open();
    await user.click(screen.getByRole('switch', { name: 'VIP senders is on' }));
    expect(saved()).toHaveLength(1);
    const { rule: input, expectedRevision, agree } = saved()[0];
    expect(expectedRevision).toBe(7);
    expect(agree).toBe(false);
    const { revision: _r, lastError: _e, ...same } = rule('r1');
    expect(input).toEqual({ ...same, enabled: false });
  });

  it('says what is missing instead of saving half a rule', async () => {
    const user = await open();
    await user.click(screen.getByRole('button', { name: 'New rule' }));
    const from = screen.getByRole('textbox', { name: 'from anybody at' });
    expect(from).toHaveFocus();
    await user.click(screen.getByRole('button', { name: 'Save and turn on' }));
    expect(screen.getByRole('alert')).toHaveTextContent('Fill in the empty line above.');
    await user.type(from, 'ada@acme.com');
    await user.tab();
    // A whole address is nobody's domain.
    expect(screen.getByRole('combobox', { name: 'Condition 1' })).toHaveValue('sender/is');
    await user.selectOptions(screen.getByRole('combobox', { name: 'Action 1' }), 'star');
    await user.click(screen.getByRole('button', { name: 'Save and turn on' }));
    expect(await screen.findByText(/^From the address ada@acme.com: star it\.$/)).toBeVisible();
    expect(saved()[0].rule).toMatchObject({
      id: null,
      name: 'From ada@acme.com',
      enabled: true,
      actions: [{ kind: 'star', labelId: null }],
    });
    expect(saved()[0].agree).toBe(false);
  });

  it('makes a new label before the rule that adds it', async () => {
    const user = await open();
    await user.click(screen.getByRole('button', { name: 'New rule' }));
    await user.selectOptions(screen.getByRole('combobox', { name: 'Condition 1' }), 'subject/contains');
    await user.type(screen.getByRole('textbox', { name: 'with a subject that has' }), 'invoice');
    await user.selectOptions(screen.getByRole('combobox', { name: 'Label' }), 'New label…');
    await user.type(screen.getByRole('textbox', { name: 'Name of the new label' }), 'Invoices');
    await user.click(screen.getByRole('button', { name: 'Save for later' }));
    await screen.findByRole('button', { name: 'New rule' });
    expect(mocks.made).toHaveBeenCalledWith('a1', 'Invoices');
    expect(saved()[0].rule).toMatchObject({
      enabled: false,
      actions: [{ kind: 'addLabel', labelId: 'made' }],
    });
  });

  it('asks for an AI only for the condition in words, and says what it gets', async () => {
    const user = await open();
    await user.click(screen.getByRole('button', { name: 'New rule' }));
    await user.click(screen.getByRole('button', { name: 'Say what it is about' }));
    expect(screen.getByRole('textbox', { name: 'About' })).toHaveFocus();
    expect(screen.getByText(/^Connect an AI you already have/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Save and turn on' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Save for later' })).toBeEnabled();
    cleanup();

    connect({});
    const again = await open();
    await again.click(screen.getByRole('button', { name: 'New rule' }));
    await again.selectOptions(screen.getByRole('combobox', { name: 'Condition 1' }), 'about');
    await again.type(screen.getByRole('textbox', { name: 'About' }), 'an unpaid bill');
    await again.selectOptions(screen.getByRole('combobox', { name: 'Action 1' }), 'archive');
    expect(
      screen.getByText(/^While this rule is on, Claude gets each new message in your inbox/),
    ).toBeVisible();
    const actions = screen.getByRole('combobox', { name: 'Action 1' });
    expect(within(actions).queryByRole('option', { name: 'move it to Junk' })).toBeNull();
    await again.click(screen.getByRole('button', { name: 'Save and turn on' }));
    await screen.findByRole('button', { name: 'New rule' });
    expect(saved()[0].agree).toBe(true);
    expect(saved()[0].rule.conditions).toEqual([about]);
  });

  it('says in the list why a rule in words waits', async () => {
    store = [rule('r2', { name: 'Bills', conditions: [about] })];
    connect({});
    status.paused = 'Claude is having problems.';
    await open();
    expect(await screen.findByText('Paused, and catches up by itself')).toBeVisible();
    expect(screen.getByText(/^Rules in words are paused: Claude is having problems\./)).toBeVisible();
    cleanup();
    status = { ...status, paused: null, agreed: false };
    await open();
    expect(await screen.findByText('Waiting for an AI')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Let Claude read it' })).toBeVisible();
    cleanup();
    connect({ provider: null });
    await open();
    expect(await screen.findByRole('button', { name: 'Choose an AI' })).toBeVisible();
  });

  it('deletes a rule only after asking, and gives the focus back', async () => {
    const user = await open();
    await user.click(screen.getByRole('button', { name: /^VIP senderss*From/ }));
    await user.click(screen.getByRole('button', { name: 'Delete' }));
    expect(screen.getByText(/What it did to mail stays/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Keep it' })).toHaveFocus();
    await user.click(screen.getByRole('button', { name: 'Delete rule' }));
    expect(await screen.findByText('Start with one of these')).toBeVisible();
    expect(screen.getByRole('button', { name: 'New rule' })).toHaveFocus();
  });

  it('is for one account at a time when there are several', async () => {
    const user = await open(['a1', 'a2']);
    expect(screen.getByRole('heading', { name: 'me@example.com' })).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'New rule' }));
    await user.selectOptions(screen.getByRole('combobox', { name: 'Account' }), 'a2');
    await user.type(screen.getByRole('textbox', { name: 'from anybody at' }), 'acme.com');
    await user.selectOptions(screen.getByRole('combobox', { name: 'Action 1' }), 'star');
    await user.click(screen.getByRole('button', { name: 'Save for later' }));
    expect(await screen.findByRole('heading', { name: 'you@example.com' })).toBeVisible();
    expect(saved()[0].rule.accountId).toBe('a2');
  });
});
