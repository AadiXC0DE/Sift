import { afterEach, describe, expect, it } from 'vitest';
import StarterKit from '@tiptap/starter-kit';
import { Editor } from '@tiptap/react';
import { LiveRange, ownRange, textIn } from './ownText';
import { QuoteBlock } from './quoteNode';
import { SignatureBlock, applySignature, composedBodyHtml } from './signature';
import { textToHtml } from './replyContext';

let editor: Editor;
const open = (content: string) => {
  editor = new Editor({
    extensions: [StarterKit.configure({ heading: false }), SignatureBlock, QuoteBlock],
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

it('puts a first signature below a prefilled message, not inside it', () => {
  open(textToHtml('First\n\nSecond'));
  applySignature(editor, '<p>Ada</p>');
  expect(editor.getText()).toMatch(/First\s+Second\s+Ada\s*$/);
});
