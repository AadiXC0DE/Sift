import { Extension, type Editor } from '@tiptap/react';
import { Plugin, PluginKey } from '@tiptap/pm/state';
import { Decoration, DecorationSet } from '@tiptap/pm/view';
import { ownSelection } from './ownText';

/**
 * A place for a prompt in the middle of a message: above the paragraph it is
 * about, which moves down for it. It is no part of the message.
 */
const key = new PluginKey<Prompt | null>('siftPrompt');
interface Prompt {
  at: number;
  dom: HTMLElement;
}

export const PromptAnchor = Extension.create({
  name: 'siftPromptAnchor',
  addProseMirrorPlugins() {
    const { editor } = this;
    return [
      new Plugin<Prompt | null>({
        key,
        state: {
          init: () => null,
          apply(tr, prompt) {
            const next = tr.getMeta(key) as Prompt | null | undefined;
            if (next !== undefined) return next;
            return prompt && { ...prompt, at: tr.mapping.map(prompt.at, -1) };
          },
        },
        props: {
          decorations(state) {
            const prompt = key.getState(state);
            if (!prompt) return null;
            const all = [
              Decoration.widget(prompt.at, prompt.dom, {
                side: -1,
                key: 'prompt',
                // Typing and clicking in it is none of the message's business.
                stopEvent: () => true,
                ignoreSelection: true,
              }),
            ];
            // The browser shows a selection only where the focus is.
            const chosen = ownSelection(editor);
            if (chosen) all.push(Decoration.inline(chosen.from, chosen.to, { class: 'sift-chosen' }));
            return DecorationSet.create(state.doc, all);
          },
        },
      }),
    ];
  },
});

export function promptElement(): HTMLElement {
  const dom = document.createElement('div');
  dom.className = 'sift-prompt';
  dom.contentEditable = 'false';
  return dom;
}

export function openPrompt(editor: Editor, dom: HTMLElement): void {
  const { $from } = editor.state.selection;
  const at = $from.depth ? $from.before(1) : 0;
  editor.view.dispatch(editor.state.tr.setMeta(key, { at, dom }).setMeta('addToHistory', false));
}

export function closePrompt(editor: Editor): void {
  if (!key.getState(editor.state)) return;
  editor.view.dispatch(editor.state.tr.setMeta(key, null).setMeta('addToHistory', false));
}
