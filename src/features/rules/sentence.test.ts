import { describe, expect, it } from 'vitest';
import type { MailRule } from '../mail-utilities/ipc';
import { EXAMPLES } from './examples';
import {
  describeThen,
  describeWhen,
  draftFrom,
  draftOf,
  emptyDraft,
  inputOf,
  missing,
  moveTo,
  needsAi,
  storedInput,
  suggestName,
  thenLine,
  tidy,
  whenLine,
  type Draft,
} from './sentence';

const rule = (over: Partial<MailRule> = {}): MailRule => ({
  id: 'r1',
  accountId: 'a',
  name: 'Old one',
  enabled: true,
  match: 'any',
  conditions: [
    { field: 'sender', op: 'contains', value: 'boss@example.com' },
    { field: 'hasAttachment', op: 'isTrue', value: '' },
  ],
  actions: [{ kind: 'addLabel', labelId: 'l1' }],
  sortOrder: 2,
  revision: 7,
  lastError: null,
  ...over,
});
const labels = [
  { id: 'l1', name: 'Work' },
  { id: 'l2', name: 'Invoices' },
];
const nameOf = (id: string) => labels.find((l) => l.id === id)?.name;

describe('a rule in the form', () => {
  it('opens an older rule and stores the same again', () => {
    const same = storedInput(rule());
    expect(same).toMatchObject({ id: 'r1', sortOrder: 2, match: 'any', enabled: true });
    expect(inputOf(draftOf(rule()))).toEqual(same);
  });

  it('keeps the condition in words and the values of the actions', () => {
    const words = rule({
      match: 'all',
      conditions: [
        { field: 'about', op: 'means', value: 'a client who asks for an invoice' },
        { field: 'sender', op: 'domain', value: 'acme.com' },
      ],
      actions: [
        { kind: 'snooze', labelId: null, value: 'monday' },
        { kind: 'draftReply', labelId: null, value: 'It goes out on Friday' },
      ],
    });
    const draft = draftOf(words);
    expect(draft.about).toBe('a client who asks for an invoice');
    expect(draft.when).toHaveLength(1);
    const again = inputOf(draft);
    expect(again.conditions.map((c) => c.field)).toEqual(['sender', 'about']);
    expect(again.actions).toEqual(words.actions);
    expect(needsAi(again)).toBe(true);
    expect(needsAi(rule())).toBe(false);
  });

  it('takes what somebody types for what they mean', () => {
    const typed = (op: 'domain' | 'is' | 'contains', value: string) => {
      const line = tidy(whenLine('sender', op, value));
      return `${line.op} ${line.value}`;
    };
    expect(typed('domain', ' acme.com ')).toBe('domain acme.com');
    expect(typed('domain', '@acme.com')).toBe('domain acme.com');
    expect(typed('domain', 'ada@acme.com')).toBe('is ada@acme.com');
    expect(typed('is', 'acme.com')).toBe('domain acme.com');
    expect(typed('is', 'mailto:ada@acme.com')).toBe('is ada@acme.com');
    expect(typed('domain', 'billing')).toBe('contains billing');
    expect(typed('contains', 'ada@acme.com')).toBe('contains ada@acme.com');
    expect(typed('domain', '')).toBe('domain ');
  });

  it('is filled in from a sentence, with a label that is still to be made', () => {
    const draft = draftFrom(
      'a',
      {
        name: 'Client invoices',
        match: 'all',
        conditions: [{ field: 'about', op: 'means', value: 'a client who asks for an invoice' }],
        actions: [
          { kind: 'addLabel', label: 'invoices', value: '' },
          { kind: 'addLabel', label: 'To send', value: '' },
          { kind: 'draftReply', label: '', value: 'It goes out on Friday' },
        ],
      },
      labels,
    );
    expect(draft.then.map((t) => t.labelId ?? t.newLabel ?? t.value)).toEqual([
      'l2',
      'To send',
      'It goes out on Friday',
    ]);
    expect(draft.enabled).toBe(false);
    expect(missing(draft)).toBeNull();
  });

  it('moves to another account by the names of its labels', () => {
    const draft = draftOf(rule({ actions: [{ kind: 'addLabel', labelId: 'l1' }] }));
    const there = moveTo(draft, 'b', nameOf, [{ id: 'x9', name: 'work' }]);
    expect(there.then[0]).toMatchObject({ labelId: 'x9', newLabel: null });
    const nowhere = moveTo(draft, 'b', nameOf, []);
    expect(nowhere.then[0]).toMatchObject({ labelId: null, newLabel: 'Work' });
  });

  it('says what is missing', () => {
    const empty = emptyDraft('a');
    expect(missing(empty)).toBe('Fill in the empty line above.');
    const filled: Draft = { ...empty, when: [whenLine('sender', 'domain', 'acme.com')] };
    expect(missing(filled)).toBe('Choose a label.');
    expect(missing({ ...filled, then: [] })).toBe('Say what should happen.');
    expect(missing({ ...filled, when: [] })).toBe('Say which mail it is about.');
    expect(missing({ ...filled, about: ' ' })).toBe('Say in a few words what it is about.');
    const both = [thenLine('snooze'), thenLine('archive')];
    expect(missing({ ...filled, then: both })).toMatch(/^Snooze brings the mail back/);
    expect(missing({ ...filled, then: [thenLine('remind', '0')] })).toMatch(/1 to 60 days/);
    expect(missing({ ...filled, then: [thenLine('remind')] })).toBeNull();
  });
});

describe('a rule as a sentence', () => {
  it('reads from left to right', () => {
    expect(describeWhen(rule())).toBe('From an address with “boss@example.com” or with a file attached');
    const about = { field: 'about', op: 'means', value: 'an unpaid bill' } as const;
    expect(describeWhen(rule({ conditions: [about] }))).toBe('About an unpaid bill');
    const from = { field: 'sender', op: 'domain', value: 'acme.com' } as const;
    expect(describeWhen(rule({ conditions: [from, about] }))).toBe(
      'From anybody at acme.com and about an unpaid bill',
    );
    expect(describeWhen(rule({ conditions: [...rule().conditions, about] }))).toMatch(
      /or with a file attached, and about an unpaid bill$/,
    );
    const actions = [
      { kind: 'addLabel', labelId: 'l2' },
      { kind: 'remind', value: '1' },
      { kind: 'snooze', value: 'monday' },
    ] as const;
    expect(describeThen([...actions], nameOf)).toBe(
      'add the label Invoices, remind me if no answer in 1 day and snooze it until Monday morning',
    );
  });

  it('gives a rule a name when nobody does', () => {
    const named = (over: Partial<Draft>) => suggestName({ ...emptyDraft('a'), ...over });
    expect(named({})).toBe('');
    expect(named({ when: [whenLine('sender', 'domain', 'acme.com')] })).toBe('From acme.com');
    expect(named({ when: [whenLine('subject', 'contains', 'invoice')] })).toBe('Invoice');
    expect(named({ when: [whenLine('hasAttachment', 'isTrue')] })).toBe('Mail with a file');
    const long = 'somebody who wants to move or cancel an appointment with us';
    expect(named({ about: long })).toBe('Somebody who wants to move or cancel an…');
  });

  it('starts with rules that only need what nobody else can know', () => {
    const asks = EXAMPLES.map((e) => missing(e.draft('a')));
    expect(asks).toEqual([null, 'Fill in the empty line above.', null, null]);
    expect(EXAMPLES.map((e) => needsAi(inputOf(e.draft('a'))))).toEqual([false, false, true, true]);
  });
});
