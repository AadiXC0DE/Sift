import { expect, it } from 'vitest';
import { fileTile } from './fileKind';

it('says what a file is by its ending', () => {
  expect(fileTile('Offer 2.PDF')).toEqual({ kind: 'pdf', text: 'PDF' });
  expect(fileTile('numbers.xlsx')).toEqual({ kind: 'sheet', text: 'XLSX' });
  expect(fileTile('photo.jpeg')).toEqual({ kind: 'picture', text: 'JPEG' });
  expect(fileTile('Readme')).toEqual({ kind: 'other', text: '' });
  expect(fileTile('letter.numbers')).toEqual({ kind: 'sheet', text: '' });
});
