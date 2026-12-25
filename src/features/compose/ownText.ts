import type { Editor } from '@tiptap/react';
import type { Slice } from '@tiptap/pm/model';
import { findPlaceholders } from '../ai/answer';
import { textToHtml } from './replyContext';

type PmDoc = Editor['state']['doc'];
export interface TextRange {
  from: number;
  to: number;
}

/** What the user wrote: everything above the signature and the quote. */
export function ownRange(doc: PmDoc): TextRange {
  let to = doc.content.size;
  doc.forEach((node, offset) => {
    if (['siftSignature', 'siftQuote'].includes(node.type.name)) to = Math.min(to, offset);
  });
  return { from: 0, to };
}

export const textIn = (doc: PmDoc, { from, to }: TextRange): string =>
  doc.textBetween(from, to, '\n\n', '\n').trim();

/**
 * Replaces one range of the message while text for it arrives. Only the final
 * text enters the undo history, so one undo brings back what was there.
 */
export class LiveRange {
  private range: TextRange;
  private readonly before: Slice;
  /** A phrase inside a paragraph stays inside it. */
  private readonly inline: boolean;

  constructor(
    private readonly editor: Editor,
    range: TextRange,
  ) {
    this.range = range;
    const { doc } = editor.state;
    this.before = doc.slice(range.from, range.to);
    const start = doc.resolve(range.from);
    this.inline = start.parent.isTextblock && start.sameParent(doc.resolve(range.to));
  }

  private replaced(change: () => void): void {
    const size = this.editor.state.doc.content.size;
    change();
    this.range = { ...this.range, to: this.range.to + this.editor.state.doc.content.size - size };
  }

  private write(text: string, addToHistory: boolean): void {
    const content = this.inline && !text.includes('\n') ? { type: 'text', text } : textToHtml(text);
    if (!text) return;
    this.replaced(() =>
      this.editor
        .chain()
        .setMeta('addToHistory', addToHistory)
        .insertContentAt(this.range, content, { updateSelection: false })
        .run(),
    );
  }

  show(text: string): void {
    this.write(text, false);
  }

  /** Put back what was there, as if nothing had happened. */
  restore(addToHistory = false): void {
    const { state, view } = this.editor;
    this.replaced(() =>
      view.dispatch(
        state.tr.replace(this.range.from, this.range.to, this.before).setMeta('addToHistory', addToHistory),
      ),
    );
  }

  /** Keep `text`, then select the first thing the user has to fill in. */
  finish(text: string): void {
    this.restore();
    this.write(text, true);
    const target = findPlaceholders(text)[0];
    const at = target && findText(this.editor.state.doc, target, this.range);
    this.editor
      .chain()
      .focus()
      .setTextSelection(at || Math.max(1, this.range.to - 1))
      .run();
  }
}

export function findText(doc: PmDoc, text: string, range: TextRange = ownRange(doc)): TextRange | null {
  let found: TextRange | null = null;
  doc.nodesBetween(range.from, range.to, (node, pos) => {
    if (found || !node.isText) return !found;
    const at = node.text?.indexOf(text) ?? -1;
    if (at >= 0) found = { from: pos + at, to: pos + at + text.length };
    return false;
  });
  return found;
}
