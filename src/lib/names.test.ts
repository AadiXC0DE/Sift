import { describe, it, expect } from 'vitest';
import { avatarHue, initials, participantsLabel, recipientsLabel } from './names';

describe('P4-T02 participants', () => {
  it('Ada, Ben, me 3', () => {
    expect(
      participantsLabel(
        [
          { n: 'Ada', e: 'a@x' },
          { n: 'Ben', e: 'b@x' },
          { e: 'me@x', me: true },
        ],
        3,
      ),
    ).toMatch(/Ada.*Ben.*3/);
  });
  it('single sender full name', () => {
    expect(participantsLabel([{ n: 'Ada Lovelace', e: 'a@x' }], 1)).toBe('Ada Lovelace');
  });
  it('unknown name -> local-part', () => {
    expect(participantsLabel([{ e: 'foo@x.com' }], 1)).toBe('foo');
  });
});

describe('P3.6 sent rows name the recipients', () => {
  it('drops the sending account and keeps the people it was sent to', () => {
    expect(
      recipientsLabel(
        [
          { n: 'Ada Lovelace', e: 'ada@x', me: true },
          { n: 'Client Team', e: 'client@x' },
        ],
        ['ada@x'],
      ),
    ).toBe('To Client');
  });

  it('matches the account address case-insensitively', () => {
    expect(recipientsLabel([{ e: 'Ada@X' }, { e: 'bob@x' }], ['ada@x'])).toBe('To bob');
  });

  it('returns null for a conversation that holds nobody but the reader', () => {
    expect(recipientsLabel([{ n: 'Ada', e: 'ada@x' }], ['ada@x'])).toBeNull();
    expect(recipientsLabel([], ['ada@x'])).toBeNull();
  });
});

describe('initials', () => {
  it.each([
    ['Anna Maria Weber', 'AW'],
    ['Weber, Anna', 'AW'],
    ['Anna Weber (via Docs)', 'AW'],
    ['"Anna Weber"', 'AW'],
    ['Dr. Berg’s practice', 'BP'],
    ['The Slow Letter', 'SL'],
    ['Deploy', 'D'],
    ['  ö. ünal ', 'ÖÜ'],
    ['王小明', '王'],
    ['🎉 Party Time 🎉', 'PT'],
    ['The', 'T'],
  ])('%s is %s', (name, letters) => {
    expect(initials('x@y.example', name)).toBe(letters);
  });

  it('takes them from the address when there is no name', () => {
    expect(initials('jonas.weber@post.example')).toBe('JW');
    expect(initials('mei+list@tern.example', '')).toBe('M');
    expect(initials('no-reply@railtickets.example')).toBe('R');
    expect(initials('mei@tern.example', 'mei@tern.example')).toBe('M');
    expect(initials('?')).toBe('?');
  });
});

describe('the colour of a person', () => {
  it('is the same however the address is written', () => {
    expect(avatarHue('Anna@Post.example')).toBe(avatarHue('anna@post.example'));
  });

  it('is spread over all of them', () => {
    const found = new Set(Array.from({ length: 200 }, (_, i) => avatarHue(`person${i}@post.example`)));
    expect(found.size).toBe(12);
  });
});
