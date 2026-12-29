import { Extension, type Editor } from '@tiptap/react';
import { Plugin, PluginKey, type EditorState } from '@tiptap/pm/state';
import { Decoration, DecorationSet } from '@tiptap/pm/view';
import type { AiFact } from '../ai/ipc';
import { titleOf } from '../facts/facts';
import { ownRange } from './ownText';

/**
 * What in a message is from other mail, underlined for the user and no part of
 * what is sent. A fact is known by its words, so changing them ends it.
 */
const key = new PluginKey<AiFact[]>('siftFacts');

/** Where some words stand in the user's own text, within one paragraph. */
function find(doc: EditorState['doc'], words: string): { from: number; to: number } | null {
  let found: { from: number; to: number } | null = null;
  const end = ownRange(doc).to;
  doc.nodesBetween(0, end, (node, pos) => {
    if (found || !node.isTextblock) return !found;
    // A character for each position, so that places in the text are places in the document.
    const at = node.textBetween(0, node.content.size, '\n', '\n').indexOf(words);
    if (at >= 0) found = { from: pos + 1 + at, to: pos + 1 + at + words.length };
    return false;
  });
  return found;
}

export const Facts = Extension.create({
  name: 'siftFacts',
  addProseMirrorPlugins: () => [
    new Plugin<AiFact[]>({
      key,
      state: {
        init: () => [],
        apply: (tr, facts) => (tr.getMeta(key) as AiFact[] | undefined) ?? facts,
      },
      props: {
        decorations(state) {
          const facts = key.getState(state) ?? [];
          if (!facts.length) return null;
          return DecorationSet.create(
            state.doc,
            facts.flatMap((fact) => {
              const at = find(state.doc, fact.text);
              const looks = { class: 'sift-fact', title: titleOf(fact), 'data-check': String(!fact.sure) };
              return at ? [Decoration.inline(at.from, at.to, looks)] : [];
            }),
          );
        },
      },
    }),
  ],
});

export function setFacts(editor: Editor, facts: AiFact[]): void {
  editor.view.dispatch(editor.state.tr.setMeta(key, facts).setMeta('addToHistory', false));
}

/** Those that are still in the message as they were, or in the text on offer. */
export const factsIn = (editor: Editor, offered = ''): AiFact[] =>
  (key.getState(editor.state) ?? []).filter(
    (fact) => offered.includes(fact.text) || find(editor.state.doc, fact.text),
  );
