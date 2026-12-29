import { describe, expect, it } from 'vitest';
import { askedFor, daysAgo, filterText, filtersOf, withFilter, without, wordsPattern } from './words';

describe('the words of a search', () => {
  it('knows the filters the parser knows and leaves the rest as text', () => {
    const q = 'offer from:jonas is:unread is:purple -label:"Big plans" http://x.test';
    expect(filtersOf(q).map(filterText)).toEqual(['From jonas', 'Unread', 'Not label Big plans']);
  });

  it('takes one filter out and keeps everything else as it was', () => {
    const q = 'offer from:jonas  "two words"';
    expect(without(q, filtersOf(q)[0])).toBe('offer "two words"');
  });

  it('says which part is being typed', () => {
    expect(askedFor('is:unread jonas web')).toEqual({ key: null, text: 'jonas web', rest: 'is:unread' });
    expect(askedFor('offer from:jo')).toEqual({ key: 'from', text: 'jo', rest: 'offer' });
    expect(askedFor('from:')).toEqual({ key: 'from', text: '', rest: '' });
    expect(askedFor('label:"Big pl')).toEqual({ key: 'label', text: 'Big pl', rest: '' });
    expect(askedFor('from:jonas ')).toBeNull();
    expect(askedFor('(a OR b)')).toBeNull();
  });

  it('puts quotes around a value of several words', () => {
    expect(withFilter('is:unread', 'label', 'Big plans')).toBe('is:unread label:"Big plans" ');
    expect(withFilter('', 'from', 'a@b.test')).toBe('from:a@b.test ');
  });

  it('marks words, and not filters, exclusions or signs that mean something in a pattern', () => {
    expect('The offer (v2) for Jonas'.split(wordsPattern('OFFER from:jonas -jonas v2')!)).toEqual([
      'The ',
      'offer',
      ' (',
      'v2',
      ') for Jonas',
    ]);
    expect('c++ and c'.split(wordsPattern('c++')!)).toEqual(['', 'c++', ' and c']);
    expect(wordsPattern('from:jonas is:unread')).toBeNull();
  });

  it('counts days across a month', () => {
    expect(daysAgo(7, new Date(2026, 2, 3, 23))).toBe('2026-02-24');
  });
});
