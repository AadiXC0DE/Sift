import { expect, it } from 'vitest';
import { Editor } from '@tiptap/react';
import StarterKit from '@tiptap/starter-kit';
import { linkHref } from './LinkPopover';

it('makes no link that runs something', () => {
  for (const typed of [
    'javascript:alert(1)',
    ' JavaScript:alert(1)',
    'java\tscript:alert(1)',
    'data:text/html,x',
    'vbscript:x',
  ]) {
    const editor = new Editor({ extensions: [StarterKit], content: '<p>word</p>' });
    editor
      .chain()
      .selectAll()
      .setLink({ href: linkHref(typed) })
      .run();
    expect(editor.getHTML(), typed).not.toMatch(/href="\s*(javascript|data|vbscript)/i);
    editor.destroy();
  }
});

it('makes what was typed into an address that opens', () => {
  expect(linkHref(' example.com/a ')).toBe('https://example.com/a');
  expect(linkHref('http://example.com')).toBe('http://example.com');
  expect(linkHref('ada@example.com')).toBe('mailto:ada@example.com');
  expect(linkHref('mailto:ada@example.com')).toBe('mailto:ada@example.com');
  expect(linkHref('  ')).toBe('');
});
