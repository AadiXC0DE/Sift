import { Extension, type Editor } from '@tiptap/react';
import { Plugin, PluginKey, type EditorState } from '@tiptap/pm/state';
import { Decoration, DecorationSet } from '@tiptap/pm/view';
import { LiveRange, contentOf, ownRange } from './ownText';

/**
 * Text that is offered but not written: grey, after the cursor, and no part of
 * the message. Typing the same words moves through it, typing anything else
 * hides it. It cannot be saved or sent, because it is never in the document.
 */
interface Ghost {
  /** The whole message as it would be, including what the user typed. */
  full: string;
  /** Shown while the text is still on its way. */
  waiting: boolean;
}

const NONE: Ghost = { full: '', waiting: false };
const key = new PluginKey<Ghost>('siftGhost');

type Doc = EditorState['doc'];

/** The user's text as it was typed; an empty message is an empty string. */
export function typed(doc: Doc): string {
  const text = doc.textBetween(0, ownRange(doc).to, '\n\n', '\n');
  return text.trim() ? text : '';
}

/** Whether the cursor is after everything the user wrote. */
export function atEnd(state: EditorState): boolean {
  const { empty, from } = state.selection;
  const own = ownRange(state.doc);
  return empty && from <= own.to && !state.doc.textBetween(from, own.to, '\n', '\n').trim();
}

/** What is left to show at the cursor. */
function rest(state: EditorState, { full }: Ghost): string {
  if (!full || !atEnd(state)) return '';
  const text = typed(state.doc);
  return full.startsWith(text) ? full.slice(text.length) : '';
}

/** Put two pieces of a sentence together the way a person would type them. */
export function join(text: string, next: string): string {
  if (!text || !next) return text + next;
  if (/\s$/.test(text)) return text + next.replace(/^[ \t]+/, '');
  return text + (/^[\s.,;:!?)’'”]/.test(next) ? '' : ' ') + next;
}

function draw(text: string, waiting: boolean): HTMLElement {
  const el = document.createElement('span');
  el.className = 'sift-ghost';
  // Announced once by the composer; read out here it would sound written.
  el.setAttribute('aria-hidden', 'true');
  el.contentEditable = 'false';
  const [first, ...paragraphs] = text.split(/\n{2,}/);
  el.append(first);
  let last: HTMLElement = el;
  for (const paragraph of paragraphs) {
    last = document.createElement('span');
    last.className = 'sift-ghost-p';
    last.textContent = paragraph;
    el.append(last);
  }
  const hint = document.createElement('kbd');
  hint.textContent = waiting ? '…' : 'Tab';
  hint.dataset.waiting = String(waiting);
  last.append(hint);
  return el;
}

export const Ghosts = Extension.create<{ onKey: (event: KeyboardEvent) => boolean }>({
  name: 'siftGhosts',
  // Before the keys of lists and the like.
  priority: 1000,
  addOptions: () => ({ onKey: () => false }),
  addProseMirrorPlugins() {
    const { onKey } = this.options;
    return [
      new Plugin<Ghost>({
        key,
        state: {
          init: () => NONE,
          apply(tr, ghost, _old, state) {
            const next = tr.getMeta(key) as Ghost | undefined;
            if (next) return next;
            // Anything typed that is not in it ends it for good.
            if (tr.docChanged && ghost.full && !ghost.full.startsWith(typed(state.doc))) return NONE;
            if (tr.docChanged && ghost.waiting && !ghost.full) return NONE;
            return ghost;
          },
        },
        props: {
          handleKeyDown: (_view, event) => onKey(event),
          attributes: (state): Record<string, string> => {
            const ghost = key.getState(state)!;
            return rest(state, ghost) || ghost.waiting ? { 'data-ghost': 'true' } : {};
          },
          decorations(state) {
            const ghost = key.getState(state)!;
            const text = rest(state, ghost);
            if (!text && !ghost.waiting) return null;
            return DecorationSet.create(state.doc, [
              Decoration.widget(state.selection.from, () => draw(text, ghost.waiting), {
                side: 1,
                key: `${text}|${ghost.waiting}`,
              }),
            ]);
          },
        },
      }),
    ];
  },
});

export function showGhost(editor: Editor, full: string, waiting = false): void {
  editor.view.dispatch(editor.state.tr.setMeta(key, { full, waiting }).setMeta('addToHistory', false));
}

/** Whether anything is on offer or on its way. */
export const hasGhost = (editor: Editor): boolean => {
  const ghost = key.getState(editor.state) ?? NONE;
  return ghost.waiting || rest(editor.state, ghost) !== '';
};

export const hideGhost = (editor: Editor): void => {
  if (key.getState(editor.state) !== NONE) showGhost(editor, '');
};

/** The text on offer at the cursor, or an empty string. */
export const ghostText = (editor: Editor): string => rest(editor.state, key.getState(editor.state) ?? NONE);

/** Write everything on offer. Returns it, for what the user must fill in. */
export function acceptGhost(editor: Editor): string {
  const text = ghostText(editor);
  if (!text) return '';
  hideGhost(editor);
  if (!typed(editor.state.doc)) {
    new LiveRange(editor, ownRange(editor.state.doc)).finish(text);
    return text;
  }
  const [first, ...others] = text.split(/\n{2,}/);
  const at = editor.state.selection.from;
  const inline = first ? (contentOf(first)[0].content ?? []) : [];
  editor.chain().focus().insertContentAt(at, inline).run();
  if (others.length) {
    // After this paragraph, not in the middle of it.
    const after = editor.state.selection.$from.after();
    const blocks = contentOf(others.join('\n\n'));
    editor.chain().insertContentAt(after, blocks, { updateSelection: true }).run();
  }
  return text;
}

/** Write only the next word. Returns what was on offer. */
export function acceptWord(editor: Editor): string {
  const text = ghostText(editor);
  const gap = /^\n+/.exec(text)?.[0];
  if (gap) {
    if (gap.length > 1) editor.commands.splitBlock();
    else editor.commands.setHardBreak();
  } else if (text) {
    // What the user has to fill in is one word, however many it has.
    const word = /^[^\S\n]*(?:\[[^\]\n]*\]|\S+)/.exec(text)?.[0] ?? text;
    editor.commands.insertContent({ type: 'text', text: word });
  }
  return text;
}
