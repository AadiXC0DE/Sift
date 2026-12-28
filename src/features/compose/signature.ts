import { Node, type Editor } from '@tiptap/react';
import { DOMParser as Reader } from '@tiptap/pm/model';
import { senderOf } from '../addresses/senders';
import { ownRange } from './ownText';
import type { Account } from '../../app/ipc/types';

export const SIGNATURE_ATTR = 'data-sift-signature';

/**
 * The one block Sift owns inside a composed body. Marking it lets a From
 * change replace exactly the signature and never the user's typed text.
 */
export const SignatureBlock = Node.create({
  name: 'siftSignature',
  group: 'block',
  content: 'block+',
  defining: true,
  parseHTML: () => [{ tag: `div[${SIGNATURE_ATTR}]` }],
  renderHTML: () => ['div', { [SIGNATURE_ATTR]: '1' }, 0],
});

/** The signature of an address, or '' when it has none. */
export const signatureSource = (accounts: Account[], accountId: string, email?: string): string =>
  senderOf(accounts, accountId, email)?.signature ?? '';

/** A signature wrapped in the marked block, ready to insert into the body. */
export function wrapSignature(raw: string): string {
  return raw ? `<div ${SIGNATURE_ATTR}="1">${raw}</div>` : '';
}

/** Body template: typing paragraph, then the signature, then any quote. */
export function composedBodyHtml(raw: string, quoteHtml = ''): string {
  return `<p></p>${wrapSignature(raw)}${quoteHtml}`;
}

type PmDoc = Editor['state']['doc'];

/** Range of the marked signature block, if the body currently has one. */
export function findSignatureRange(doc: PmDoc): { from: number; to: number } | null {
  const hits: { from: number; to: number }[] = [];
  doc.descendants((node, pos) => {
    if (hits.length) return false;
    if (node.type.name === 'siftSignature') hits.push({ from: pos, to: pos + node.nodeSize });
    return true;
  });
  return hits[0] ?? null;
}

/** Where a first signature goes: below everything written, above any quote. */
export const signatureInsertPos = (doc: PmDoc): number => ownRange(doc).to;

/**
 * Apply `raw` as the body's signature. Replaces the marked block in place when
 * one exists, inserts it after the leading block otherwise, and removes it
 * when the account has no signature. One transaction, so undo reverts it as a
 * single step.
 */
export function applySignature(editor: Editor, raw: string): void {
  const range = findSignatureRange(editor.state.doc);
  if (range) {
    if (raw) {
      editor
        .chain()
        .insertContentAt({ from: range.from + 1, to: range.to - 1 }, raw)
        .run();
    } else if (editor.state.doc.childCount > 1) {
      editor.chain().deleteRange(range).run();
    } else {
      editor
        .chain()
        .insertContentAt({ from: range.from + 1, to: range.to - 1 }, '')
        .run();
    }
    return;
  }
  if (raw) editor.chain().insertContentAt(signatureInsertPos(editor.state.doc), wrapSignature(raw)).run();
}

/** A signature the way the editor stores it. */
function read(editor: Editor, raw: string) {
  const holder = document.createElement('div');
  holder.innerHTML = wrapSignature(raw);
  return Reader.fromSchema(editor.schema).parse(holder).firstChild;
}

/**
 * Put the signature of another address in place of the one that is there. Words
 * the user wrote into it are theirs, so it stays as it is then, and one they
 * took out stays out.
 */
export function swapSignature(editor: Editor, before: string, after: string): void {
  const range = findSignatureRange(editor.state.doc);
  if (!before) {
    if (!range) applySignature(editor, after);
    return;
  }
  const there = range && editor.state.doc.nodeAt(range.from);
  if (there && read(editor, before)?.eq(there)) applySignature(editor, after);
}
