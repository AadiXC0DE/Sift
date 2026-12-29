import { describe, expect, it } from 'vitest';
import type { MailFile } from './ipc';
import { byMonth, splitName, tileText, whoText } from './words';

const at = (year: number, month: number, day = 5) => new Date(year, month - 1, day).getTime();
const file = (time: number) => ({ at: time }) as MailFile;

describe('files', () => {
  it('stand under the month they came in, with the year when it is another one', () => {
    const lines = byMonth([file(at(2026, 2)), file(at(2026, 2, 1)), file(at(2025, 2))], at(2026, 3));
    expect(lines.map((l) => ('heading' in l ? l.heading : l.index))).toEqual([
      'February',
      0,
      1,
      'February 2025',
      2,
    ]);
  });

  it('keep their ending when the name is cut', () => {
    expect(splitName('offer.final.pdf')).toEqual(['offer.final', '.pdf']);
    expect(splitName('.gitignore')).toEqual(['.gitignore', '']);
    expect(splitName('Minutes of 3. December')).toEqual(['Minutes of 3. December', '']);
    expect(tileText('a.jpeg')).toBe('JPEG');
    expect(tileText('a.numbers')).toBe('');
    expect(tileText('README')).toBe('');
  });

  it('say who sent them, or whom they went to', () => {
    const jonas = { n: 'Jonas Weber', e: 'jonas@x.example' };
    const mei = { e: 'mei@x.example' };
    expect(whoText({ people: [jonas], sent: false })).toBe('Jonas Weber');
    expect(whoText({ people: [mei, jonas], sent: true })).toBe('To mei@x.example and 1 more');
    expect(whoText({ people: [], sent: true })).toBe('Sent by you');
  });
});
