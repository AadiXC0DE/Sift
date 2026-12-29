import { describe, expect, it } from 'vitest';
import type { AttachmentRef } from '../../app/ipc/types';
import { withArrived } from './useDraftFiles';

const file = (name: string, partId: string | null, path = ''): AttachmentRef => ({
  name,
  mime: 'text/plain',
  size: 1,
  path,
  gmail: partId ? { messageId: 'm', partId } : undefined,
});

describe('files that arrive while a draft is open', () => {
  it('fills in what waited and leaves everything else', () => {
    const own = file('mine.txt', null, '/tmp/mine.txt');
    const here = [file('a.txt', '2', '/d/a.txt'), file('a.txt', '3', '/d/2/a.txt')];
    expect(withArrived([file('a.txt', '3'), own], here)).toEqual([here[1], own]);
  });

  it('keeps a file that has not come', () => {
    const one = file('a.txt', '2');
    expect(withArrived([one], [one])).toEqual([one]);
    expect(withArrived([one], [])).toEqual([one]);
  });
});
