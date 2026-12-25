import { expect, it } from 'vitest';
import { expandSnippet, matchSnippets } from './snippetsStore';

it('fills in what is known and leaves the rest visible', () => {
  const now = new Date(2026, 11, 25);
  expect(
    expandSnippet('Hi {first_name}, {my_name} here', { to: { n: 'Ada Lovelace', e: 'a@x' }, myName: 'Ben' }),
  ).toBe('Hi Ada, Ben here');
  expect(expandSnippet('Hi {first_name}', { to: { n: 'Lovelace, Ada', e: 'a@x' } })).toBe('Hi Ada');
  expect(expandSnippet('Hi {first_name} {unknown}', { to: { e: 'a@x' } })).toBe('Hi {first_name} {unknown}');
  expect(expandSnippet('{date}', { now })).toContain('2026');
});

it('ranks prefix matches first', () => {
  const list = ['reintro', 'intro', 'thanks'].map((name) => ({ name, body: 'x' }));
  expect(matchSnippets(list, 'int').map((s) => s.name)).toEqual(['intro', 'reintro']);
});
