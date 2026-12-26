import { describe, expect, it } from 'vitest';
import type { AiStep } from '../ai/ipc';
import { describeSteps } from '../actions/steps';
import { pickPerson } from './wish';

const step = (what: AiStep['what'], label = '', until: number | null = null): AiStep => ({
  what,
  label,
  until,
});

describe('what will change, in words', () => {
  it('reads as one sentence, before and after', () => {
    const steps = [step('label', 'Invoices'), step('markRead'), step('archive')];
    expect(describeSteps(steps, 7)).toBe(
      'Add Invoices to 7 conversations, mark them as read and archive them',
    );
    expect(describeSteps(steps, 1, true)).toBe(
      'Added Invoices to the conversation, marked it as read and archived it',
    );
    expect(describeSteps([step('trash')], 2)).toBe('Move 2 conversations to Trash');
    expect(describeSteps([step('snooze', '', Date.now())], 1)).toMatch(/^Snooze the conversation until .+/);
  });
});

describe('who a name means', () => {
  const contact = (name: string, email: string, useCount = 1) => ({ name, email, useCount, lastUsedAt: 0 });
  it('is one person with exactly that name, or nobody', () => {
    const joanna = contact('Joanna Smith', 'joanna@x.example', 90);
    const hannah = contact('', 'hannah@x.example', 80);
    const ann = contact('Ann Lee', 'ann.lee@x.example', 1);
    const annAtHome = contact('Ann Lee', 'lee@home.example', 5);
    expect(pickPerson('ann', [joanna, hannah])).toBeNull();
    expect(pickPerson('Ann', [joanna, hannah, ann, annAtHome])).toBe(annAtHome);
    expect(pickPerson('ann', [ann, contact('Ann Berg', 'berg@x.example')])).toBeNull();
    expect(pickPerson('ann berg', [ann, contact('Ann Berg', 'berg@x.example')])?.email).toBe(
      'berg@x.example',
    );
    expect(pickPerson('hannah', [hannah])).toBe(hannah);
  });
  it('is never a stranger who only uses that name', () => {
    const boss = contact('Ann Lee', 'ann@work.example', 0);
    const fraud = contact('Ann Lee', 'ann.lee@free.example', 0);
    expect(pickPerson('ann', [boss, fraud])).toBeNull();
    expect(pickPerson('ann', [fraud, { ...boss, useCount: 3 }])?.email).toBe('ann@work.example');
    // The same address, known to two accounts.
    expect(pickPerson('ann', [boss, { ...boss }])).toBe(boss);
  });
});
