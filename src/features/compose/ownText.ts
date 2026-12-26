import type { Editor, JSONContent } from '@tiptap/react';
import type { Slice } from '@tiptap/pm/model';
import { findPlaceholders } from '../ai/answer';

type PmDoc = Editor['state']['doc'];
export interface TextRange {
  from: number;
  to: number;
}

const NOT_OWN = ['siftSignature', 'siftQuote', 'siftForward'];
/** A forward whose block was lost, for example in a draft saved elsewhere. */
const FORWARD_LINE = /^-{5,} ?Forwarded message/;

/**
 * What the user wrote: everything above the signature, the quoted message or
 * the forwarded one. Those are never sent to an AI from here nor replaced.
 */
export function ownRange(doc: PmDoc): TextRange {
  let to = doc.content.size;
  doc.forEach((node, offset) => {
    if (NOT_OWN.includes(node.type.name) || FORWARD_LINE.test(node.textContent)) to = Math.min(to, offset);
  });
  return { from: 0, to };
}

/** The part of a selection that is the user's own text, if there is one. */
export function ownSelection(editor: Editor): TextRange | null {
  const { from, to } = editor.state.selection;
  const own = ownRange(editor.state.doc);
  const range = { from: Math.max(from, own.from), to: Math.min(to, own.to) };
  // Across paragraphs it means all of them: half a sentence can't be rewritten.
  const [start, end] = [editor.state.doc.resolve(range.from), editor.state.doc.resolve(range.to)];
  if (range.from < range.to && !start.sameParent(end)) {
    if (start.parent.isTextblock) range.from = start.start();
    if (end.parent.isTextblock) range.to = end.end();
  }
  return range.from < range.to && textIn(editor.state.doc, range) ? range : null;
}

/**
 * Text with just enough marks to survive a rewrite: `- ` and `1. ` for lists
 * and `[words](address)` for links. Bold and italic are not kept.
 */
export function textIn(doc: PmDoc, { from, to }: TextRange): string {
  let out = '';
  let last = '';
  doc.nodesBetween(from, to, (node, pos) => {
    if (!node.isTextblock) return true;
    let text = '';
    node.forEach((child, offset) => {
      if (child.type.name === 'hardBreak') text += '\n';
      if (!child.isText) return;
      const at = pos + 1 + offset;
      const part = (child.text ?? '').slice(Math.max(0, from - at), Math.max(0, to - at));
      const href = child.marks.find((m) => m.type.name === 'link')?.attrs.href as string | undefined;
      text += part && href && part !== href ? `[${part}](${href})` : part;
    });
    const { mark, list } = listPlace(doc, pos);
    // The items of one list stay together; everything else is a paragraph.
    out += (out ? (list && list === last ? '\n' : '\n\n') : '') + mark + text;
    last = list;
    return false;
  });
  return out.trim();
}

/** Which list a block is in, and the mark its line starts with. */
function listPlace(doc: PmDoc, pos: number): { mark: string; list: string } {
  const at = doc.resolve(pos);
  for (let d = at.depth; d > 0; d--) {
    if (at.node(d).type.name !== 'listItem') continue;
    const mark = at.node(d - 1).type.name === 'orderedList' ? `${at.index(d - 1) + 1}. ` : '- ';
    return { mark: at.index(d) === 0 ? mark : '', list: String(at.before(d - 1)) };
  }
  return { mark: '', list: '' };
}

const LINK = /\[([^\][\n]+)\]\((https?:[^\s)]+|mailto:[^\s)]+)\)/g;

/** The other way round. Only addresses that were in the message become links. */
export function contentOf(text: string, known: ReadonlySet<string> = new Set()): JSONContent[] {
  const inline = (line: string): JSONContent[] => {
    const out: JSONContent[] = [];
    let at = 0;
    for (const m of line.matchAll(LINK)) {
      if (m.index > at) out.push({ type: 'text', text: line.slice(at, m.index) });
      out.push({
        type: 'text',
        text: m[1],
        ...(known.has(m[2]) ? { marks: [{ type: 'link', attrs: { href: m[2] } }] } : {}),
      });
      at = m.index + m[0].length;
    }
    if (at < line.length) out.push({ type: 'text', text: line.slice(at) });
    return out;
  };
  const paragraph = (lines: string[]): JSONContent => ({
    type: 'paragraph',
    content: lines.flatMap((line, i) => (i ? [{ type: 'hardBreak' }, ...inline(line)] : inline(line))),
  });
  const blocks: JSONContent[] = [];
  let open: { kind: string; lines: string[] } | null = null;
  const close = () => {
    if (!open) return;
    const { kind, lines } = open;
    blocks.push(
      kind === 'paragraph'
        ? paragraph(lines)
        : { type: kind, content: lines.map((l) => ({ type: 'listItem', content: [paragraph([l])] })) },
    );
    open = null;
  };
  for (const line of text.replace(/\r\n?/g, '\n').split('\n')) {
    const item = /^(?:([-*•])|\d{1,2}[.)])\s+(.+)$/.exec(line.trim());
    const kind = !item ? 'paragraph' : item[1] ? 'bulletList' : 'orderedList';
    if (!line.trim()) {
      close();
      continue;
    }
    if (open && open.kind !== kind) close();
    open ??= { kind, lines: [] };
    open.lines.push(item ? item[2] : line);
  }
  close();
  return blocks.length ? blocks : [{ type: 'paragraph' }];
}

function linksIn(doc: PmDoc, { from, to }: TextRange): Set<string> {
  const found = new Set<string>();
  doc.nodesBetween(from, to, (node) => {
    for (const mark of node.marks) if (mark.type.name === 'link') found.add(mark.attrs.href as string);
  });
  return found;
}

/**
 * Replaces one range of the message while text for it arrives. Only the final
 * text enters the undo history, so one undo brings back what was there.
 */
export class LiveRange {
  private range: TextRange;
  private readonly before: Slice;
  /** A phrase inside a paragraph stays inside it. */
  private readonly inline: boolean;
  private readonly links: Set<string>;

  constructor(
    private readonly editor: Editor,
    range: TextRange,
  ) {
    this.range = range;
    const { doc } = editor.state;
    this.before = doc.slice(range.from, range.to);
    this.links = linksIn(doc, range);
    const start = doc.resolve(range.from);
    this.inline = start.parent.isTextblock && start.sameParent(doc.resolve(range.to));
  }

  private replaced(change: () => void): void {
    const size = this.editor.state.doc.content.size;
    change();
    this.range = { ...this.range, to: this.range.to + this.editor.state.doc.content.size - size };
  }

  private write(text: string, addToHistory: boolean): void {
    if (!text) return;
    const blocks = contentOf(text, this.links);
    const content =
      this.inline && blocks.length === 1 && blocks[0].type === 'paragraph' ? blocks[0].content : blocks;
    this.replaced(() =>
      this.editor
        .chain()
        .setMeta('addToHistory', addToHistory)
        .insertContentAt(this.range, content ?? [], { updateSelection: false })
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

/** Where a text stands: in `range`, or anywhere but in what somebody else wrote. */
export function findText(doc: PmDoc, text: string, range?: TextRange): TextRange | null {
  let found: TextRange | null = null;
  doc.nodesBetween(range?.from ?? 0, range?.to ?? doc.content.size, (node, pos) => {
    if (!range && (node.type.name === 'siftQuote' || node.type.name === 'siftForward')) return false;
    if (found || !node.isText) return !found;
    const at = node.text?.indexOf(text) ?? -1;
    if (at >= 0) found = { from: pos + at, to: pos + at + text.length };
    return false;
  });
  return found;
}
