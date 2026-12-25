import { afterEach, describe, expect, it } from 'vitest';
import StarterKit from '@tiptap/starter-kit';
import { Editor } from '@tiptap/react';
import { LiveRange, ownRange, ownSelection, textIn } from './ownText';
import { forwardHtml } from './quote';
import { ForwardBlock, QuoteBlock } from './quoteNode';
import { SignatureBlock, applySignature, composedBodyHtml } from './signature';
import { textToHtml } from './replyContext';

let editor: Editor;
const open = (content: string) => {
  editor = new Editor({
    extensions: [StarterKit.configure({ heading: false }), SignatureBlock, QuoteBlock, ForwardBlock],
    content,
  });
  return editor;
};
const own = () => textIn(editor.state.doc, ownRange(editor.state.doc));
afterEach(() => editor.destroy());

const QUOTE =
  '<details data-sift-quote="1" data-attribution="Ana wrote"><blockquote><p>old</p></blockquote></details>';

describe('writing into a message', () => {
  it('replaces only what the user wrote, never the signature or the quote', () => {
    open(composedBodyHtml('<p>Ada</p>', QUOTE));
    const live = new LiveRange(editor, ownRange(editor.state.doc));
    live.show('Hi');
    live.show('Hi,\n\nFriday');
    live.finish('Hi,\n\nFriday works.');
    expect(own()).toBe('Hi,\n\nFriday works.');
    expect(editor.getHTML()).toContain('Ada');
    expect(editor.getHTML()).toContain('old');
    expect(editor.getHTML().match(/data-sift-signature/g)).toHaveLength(1);
  });

  it('is one step to undo, however many updates it took', () => {
    open('<p>my words</p>');
    const live = new LiveRange(editor, ownRange(editor.state.doc));
    for (const text of ['A', 'A b', 'A b c']) live.show(text);
    live.finish('A b c.');
    expect(own()).toBe('A b c.');
    editor.commands.undo();
    expect(own()).toBe('my words');
  });

  it('leaves no trace when it is stopped', () => {
    open('<p>keep <strong>this</strong></p>');
    const before = editor.getHTML();
    const live = new LiveRange(editor, ownRange(editor.state.doc));
    live.show('Something\n\nelse');
    live.restore();
    expect(editor.getHTML()).toBe(before);
  });

  it('keeps a rewritten phrase inside its sentence', () => {
    open('<p>We will very much try to come.</p>');
    const from = 9;
    new LiveRange(editor, { from, to: from + 'very much try to'.length }).finish('probably');
    expect(own()).toBe('We will probably come.');
  });

  it('selects the first gap for the user to fill in', () => {
    open('<p></p>');
    new LiveRange(editor, ownRange(editor.state.doc)).finish('See you [date] at [time].');
    const { from, to } = editor.state.selection;
    expect(editor.state.doc.textBetween(from, to)).toBe('[date]');
  });
});

describe('what a rewrite may touch', () => {
  const RICH =
    '<p>See <a href="https://x.com/a">the plan</a>.</p><ul><li><p>one</p></li><li><p>two</p></li></ul><ol><li><p>first</p></li></ol>';

  it('keeps links and lists through a rewrite', () => {
    open(RICH);
    const text = own();
    expect(text).toBe('See [the plan](https://x.com/a).\n\n- one\n- two\n\n1. first');
    new LiveRange(editor, ownRange(editor.state.doc)).finish(text.replace('one', 'uno'));
    const html = editor.getHTML();
    expect(html).toContain('href="https://x.com/a"');
    expect(html).toContain('<li><p>uno</p></li><li><p>two</p></li>');
    expect(html).toContain('<ol');
  });

  it('never makes a link to an address the message did not have', () => {
    open('<p>Hi</p>');
    new LiveRange(editor, ownRange(editor.state.doc)).finish('See [this](https://evil.example/x).');
    expect(editor.getHTML()).not.toContain('evil.example');
    expect(own()).toBe('See this.');
  });

  it('leaves a forwarded message alone, and so does a signature', () => {
    const forward = forwardHtml({ from: { e: 'a@x.com' }, to: [], subject: 's' }, { text: 'private words' });
    open(composedBodyHtml('', forward));
    expect(own()).toBe('');
    applySignature(editor, '<p>Ada</p>');
    new LiveRange(editor, ownRange(editor.state.doc)).finish('FYI');
    expect(editor.getText()).toMatch(/FYI\s+Ada\s+-+ Forwarded message[\s\S]+private words/);
  });

  it('takes whole paragraphs when a selection crosses them, and only the words inside one', () => {
    open('<p>First one here</p><p>Second one here</p>');
    editor.commands.setTextSelection({ from: 7, to: 22 });
    expect(textIn(editor.state.doc, ownSelection(editor)!)).toMatch(/^First one here\s+Second one here$/);
    editor.commands.setTextSelection({ from: 7, to: 10 });
    expect(textIn(editor.state.doc, ownSelection(editor)!)).toBe('one');
  });

  it('limits "select all" to the text above the signature and the quote', () => {
    open('<p>mine</p>' + composedBodyHtml('<p>Ada</p>', QUOTE).replace('<p></p>', ''));
    editor.commands.selectAll();
    expect(textIn(editor.state.doc, ownSelection(editor)!)).toBe('mine');
  });
});

it('puts a first signature below a prefilled message, not inside it', () => {
  open(textToHtml('First\n\nSecond'));
  applySignature(editor, '<p>Ada</p>');
  expect(editor.getText()).toMatch(/First\s+Second\s+Ada\s*$/);
});
