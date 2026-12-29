import { describe, expect, it } from 'vitest';
import { pauseEnd } from './pause';

const at = (day: number, hour: number) => new Date(2026, 11, day, hour).getTime();

describe('pauseEnd', () => {
  it('is an hour from now, or this evening', () => {
    expect(pauseEnd('hour', at(29, 10))).toBe(at(29, 11));
    expect(pauseEnd('evening', at(29, 10))).toBe(at(29, 18));
  });
  it('is the next morning, which at night is the same day', () => {
    expect(pauseEnd('tomorrow', at(29, 22))).toBe(at(30, 8));
    expect(pauseEnd('tomorrow', at(30, 2))).toBe(at(30, 8));
  });
});
