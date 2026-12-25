import { describe, expect, it } from 'vitest';
import { findPlaceholders, readAnswer } from './answer';

describe('readAnswer', () => {
  it('separates statements, facts and what is waiting for the user', () => {
    const lines = readAnswer('The contract is ready.\n- Signed Friday\n* Send the invoice\n\n');
    expect(lines.map((l) => l.kind)).toEqual(['text', 'item', 'ask']);
    expect(lines[2].pieces).toEqual(['Send the invoice']);
  });

  it('reads citations and joins neighbours', () => {
    expect(readAnswer('Yes [1]. Moved to May [2, 3][4].')[0].pieces).toEqual([
      'Yes',
      { cite: [1] },
      '. Moved to May',
      { cite: [2, 3, 4] },
      '.',
    ]);
  });

  it('hides a citation that is still being written', () => {
    expect(readAnswer('Signed [1')[0].pieces).toEqual(['Signed']);
  });

  it('never turns a link or tag into anything but text', () => {
    const line = '<img src=x> [click](https://x.com)';
    expect(readAnswer(line)[0].pieces).toEqual([line]);
  });
});

it('finds each placeholder once', () => {
  expect(findPlaceholders('See you [date] at [time], or [date].')).toEqual(['[date]', '[time]']);
});
