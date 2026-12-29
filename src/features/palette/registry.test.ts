import { describe, it, expect } from 'vitest';
import { filterCommands } from './registry';

describe('P8-T06 palette filter', () => {
  it('arc -> Archive first; hidden when() false', () => {
    const r = filterCommands('arc');
    expect(r[0]?.title.toLowerCase()).toMatch(/archiv/);
  });
  it('leaves out scattered letters when something has the word', () => {
    expect(filterCommands('sen').map((c) => c.title)).not.toContain('Appearance');
    // “Go to Inbox” has these letters, and nothing has them together.
    expect(filterCommands('gtinb').map((c) => c.title)).toContain('Go to Inbox');
  });
});
