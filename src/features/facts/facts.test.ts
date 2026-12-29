import { expect, it } from 'vitest';
import type { AiFact } from '../ai/ipc';
import { byOrigin, nameOf, passagesOf, piecesOf } from './facts';

const fact = (text: string, messageId = 'm1', file?: string): AiFact => ({
  text,
  sure: true,
  said: `It says ${text}.`,
  source: {
    n: 1,
    accountId: 'a',
    threadId: 't',
    messageId,
    from: 'Print Works',
    subject: 'Re: AW: Invoice 2041',
    at: 0,
    file,
  },
});

it('puts what is from the same message or file together', () => {
  const all = byOrigin([fact('€1,840'), fact('Friday'), fact('12 m', 'm1', 'offer.pdf'), fact('Oak', 'm2')]);
  expect(all.map((o) => o.facts.map((f) => f.text))).toEqual([['€1,840', 'Friday'], ['12 m'], ['Oak']]);
  expect(all.map((o) => nameOf(o.source))).toEqual(['Invoice 2041', 'offer.pdf', 'Invoice 2041']);
});

it('says a sentence once, however much is from it', () => {
  const [sum, day] = [fact('€1,840'), { ...fact('Friday'), said: 'It says €1,840.' }];
  expect(passagesOf([sum, day, fact('Oak')])).toEqual([
    { said: 'It says €1,840.', facts: [sum, day] },
    { said: 'It says Oak.', facts: [fact('Oak')] },
  ]);
});

it('cuts a text at its facts, in the order they stand', () => {
  const friday = fact('Friday');
  const sum = fact('€1,840');
  expect(piecesOf('It is €1,840, due Friday.', [friday, sum, fact('gone')])).toEqual([
    'It is ',
    { fact: sum },
    ', due ',
    { fact: friday },
    '.',
  ]);
  // One inside another is part of it.
  expect(piecesOf('on Friday 16', [fact('Friday 16'), friday])).toEqual(['on ', { fact: fact('Friday 16') }]);
  expect(piecesOf('Hi', [])).toEqual(['Hi']);
});
