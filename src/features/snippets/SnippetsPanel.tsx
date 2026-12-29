import { useEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { MessageSquareText, Plus } from 'lucide-react';
import { readSiftError } from '../../lib/siftError';
import { useAccounts } from '../../stores/accountsStore';
import { Button } from '../../ui/Button';
import { EmptyState } from '../../ui/EmptyState';
import type { Snippet } from '../../app/ipc/types';
import { SnippetText } from './SnippetText';
import { useSnippets } from './snippetsStore';

import '../../styles/snippets.css';

const NEW = '';
const EMPTY: Snippet = { name: '', body: '', subject: '' };
/** Somebody to show it with. */
const SAMPLE = { n: 'Anna Keller', e: 'anna@example.com' };
const INSERTS = [
  ['First name', '{first_name}'],
  ['Full name', '{name}'],
  ['My name', '{my_name}'],
  ['Date', '{date}'],
  ['Gap', '[amount]'],
] as const;

/** Settings, Snippets: the list, and beside it the one being written with how it will look. */
export function SnippetsPanel() {
  const { snippets, loaded, load, save } = useSnippets();
  const myName = useAccounts((s) => s.accounts[0]?.display_name ?? undefined);
  /** The name of the one that is open, `NEW` for one not saved yet. */
  const [chosen, setChosen] = useState<string | null>(null);
  /** What was changed and not saved, by the name it is stored under. */
  const [edits, setEdits] = useState<Record<string, Snippet>>({});
  const [error, setError] = useState<string | null>(null);
  const nameField = useRef<HTMLInputElement>(null);
  const textField = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    void load();
  }, [load]);

  const open = chosen ?? snippets[0]?.name ?? null;
  const stored = snippets.find((s) => s.name === open);
  const value = open === null ? null : { ...EMPTY, ...(edits[open] ?? stored) };
  const changed = open !== null && edits[open] !== undefined;

  const choose = (name: string) => {
    setChosen(name);
    setError(null);
  };
  const create = () => {
    // At once: what is typed next belongs in the field.
    flushSync(() => {
      choose(NEW);
      setEdits((all) => ({ ...all, [NEW]: all[NEW] ?? EMPTY }));
    });
    nameField.current?.focus();
  };
  const edit = (patch: Partial<Snippet>) => {
    if (open === null || !value) return;
    setEdits((all) => ({ ...all, [open]: { ...value, ...patch } }));
  };
  const forget = (name: string) =>
    setEdits((all) => Object.fromEntries(Object.entries(all).filter(([key]) => key !== name)));

  const commit = async (next: Snippet | null) => {
    if (open === null) return;
    const others = snippets.filter((s) => s.name !== open);
    try {
      await save(next ? [...others, next] : others);
      // It may have been given a tidier name than was typed.
      const now = useSnippets.getState().snippets;
      const mine = next && now.find((s) => !others.some((o) => o.name === s.name));
      forget(open);
      choose(mine?.name ?? now[0]?.name ?? NEW);
      if (!mine && !now.length) setChosen(null);
    } catch (e) {
      setError(readSiftError(e).message);
    }
  };

  const insert = (what: string) => {
    const field = textField.current;
    if (!field || !value) return;
    const { selectionStart: from, selectionEnd: to } = field;
    flushSync(() => edit({ body: value.body.slice(0, from) + what + value.body.slice(to) }));
    field.focus();
    // The words of a gap are there to be replaced.
    const gap = what.startsWith('[');
    field.setSelectionRange(from + (gap ? 1 : what.length), from + what.length - (gap ? 1 : 0));
  };

  if (!loaded && !snippets.length) return null;
  if (!value) {
    return (
      <div className="sift-snippet-none">
        <EmptyState
          icon={<MessageSquareText size={22} aria-hidden="true" />}
          line="No snippets yet"
          sub="Save text you write often. In a message, type ; and its name."
        />
        <Button onClick={create}>New snippet</Button>
      </div>
    );
  }

  const rows = edits[NEW] ? [...snippets, { ...edits[NEW], name: NEW }] : snippets;
  const context = { to: SAMPLE, myName };
  return (
    <div className="sift-snippet-panes">
      <div className="sift-snippet-list">
        <ul aria-label="Your snippets">
          {rows.map((s) => (
            <li key={s.name}>
              <button
                type="button"
                className="sift-snippet-row"
                aria-current={s.name === open || undefined}
                onClick={() => choose(s.name)}
              >
                <b>{s.name ? `;${s.name}` : 'New'}</b>
                <span>{s.name in edits ? 'Not saved' : s.body}</span>
              </button>
            </li>
          ))}
        </ul>
        <Button onClick={create}>
          <Plus size={14} aria-hidden="true" />
          New snippet
        </Button>
      </div>
      <form
        className="sift-form sift-snippet-edit"
        onSubmit={(e) => {
          e.preventDefault();
          void commit(value);
        }}
      >
        <div className="sift-snippet-heads">
          <label>
            Name
            <input
              ref={nameField}
              className="sift-field"
              value={value.name}
              onChange={(e) => edit({ name: e.target.value })}
              placeholder="intro"
            />
          </label>
          <label>
            Subject, for a new message
            <input
              className="sift-field"
              value={value.subject}
              onChange={(e) => edit({ subject: e.target.value })}
              placeholder="Leave empty to keep yours"
            />
          </label>
        </div>
        <label>
          Text
          <textarea
            ref={textField}
            aria-label="Text"
            className="sift-field"
            rows={5}
            value={value.body}
            onChange={(e) => edit({ body: e.target.value })}
            placeholder="Hi {first_name}, nice to meet you."
          />
        </label>
        <div className="sift-snippet-inserts" role="group" aria-label="Insert">
          {INSERTS.map(([label, what]) => (
            <button
              key={label}
              type="button"
              title={what.startsWith('[') ? 'To fill in before the message is sent' : `Inserts ${what}`}
              onClick={() => insert(what)}
            >
              <Plus size={11} aria-hidden="true" />
              {label}
            </button>
          ))}
        </div>
        {value.body.trim() && (
          <section className="sift-snippet-preview" aria-label="Preview">
            <header>
              Written to {SAMPLE.n}
              {value.subject && (
                <b>
                  <SnippetText text={value.subject} context={context} />
                </b>
              )}
            </header>
            <p>
              <SnippetText text={value.body} context={context} />
            </p>
          </section>
        )}
        {error && <p role="alert">{error}</p>}
        <div>
          {stored && (
            <Button type="button" variant="ghost" onClick={() => void commit(null)}>
              Delete
            </Button>
          )}
          <span />
          {changed && (
            <Button
              type="button"
              onClick={() => {
                forget(open!);
                choose(stored?.name ?? snippets[0]?.name ?? NEW);
                if (!stored && !snippets.length) setChosen(null);
              }}
            >
              Cancel
            </Button>
          )}
          <Button type="submit" variant="primary" disabled={!changed}>
            Save snippet
          </Button>
        </div>
      </form>
    </div>
  );
}
