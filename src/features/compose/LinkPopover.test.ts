import { expect, it } from 'vitest';
import { linkHref } from './LinkPopover';

it('makes what was typed into an address that opens', () => {
  expect(linkHref(' example.com/a ')).toBe('https://example.com/a');
  expect(linkHref('http://example.com')).toBe('http://example.com');
  expect(linkHref('ada@example.com')).toBe('mailto:ada@example.com');
  expect(linkHref('mailto:ada@example.com')).toBe('mailto:ada@example.com');
  expect(linkHref('  ')).toBe('');
});
