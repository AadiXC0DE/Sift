import { describe, expect, it } from 'vitest';
import type { AiStep } from '../ai/ipc';
import { describeChange } from './wish';

const step = (what: AiStep['what'], label = '', until: number | null = null): AiStep => ({
  what,
  label,
  until,
});

describe('what will change, in words', () => {
  it('reads as one sentence, before and after', () => {
    const steps = [step('label', 'Invoices'), step('markRead'), step('archive')];
    expect(describeChange(steps, 7)).toBe(
      'Add Invoices to 7 conversations, mark them as read and archive them',
    );
    expect(describeChange(steps, 1, true)).toBe(
      'Added Invoices to the conversation, marked it as read and archived it',
    );
    expect(describeChange([step('trash')], 2)).toBe('Move 2 conversations to Trash');
    expect(describeChange([step('snooze', '', Date.now())], 1)).toMatch(/^Snooze the conversation until .+/);
  });
});
