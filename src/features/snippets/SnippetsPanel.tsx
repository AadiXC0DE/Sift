import { useEffect, useState } from 'react';
import { readSiftError } from '../../lib/siftError';
import { Button } from '../../ui/Button';
import type { Snippet } from '../../app/ipc/types';
import { SNIPPET_VARIABLES, useSnippets } from './snippetsStore';

/** Settings → Snippets: write, change and delete reusable text. */
export function SnippetsPanel() {
  const { snippets, load, save } = useSnippets();
  /** The name being edited, `''` for a new snippet, null when none is. */
  const [editing, setEditing] = useState<string | null>(null);
  const [name, setName] = useState('');
  const [body, setBody] = useState('');
  const [subject, setSubject] = useState('');
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    void load();
  }, [load]);

  const open = (snippet?: Snippet) => {
    setEditing(snippet?.name ?? '');
    setName(snippet?.name ?? '');
    setBody(snippet?.body ?? '');
    setSubject(snippet?.subject ?? '');
    setError(null);
  };
  const commit = async (next: Snippet[]) => {
    try {
      await save(next);
      setEditing(null);
    } catch (e) {
      setError(readSiftError(e).message);
    }
  };
  const others = snippets.filter((s) => s.name !== editing);

  if (editing !== null) {
    return (
      <form
        className="sift-form"
        onSubmit={(e) => {
          e.preventDefault();
          void commit([...others, { name, body, subject }]);
        }}
      >
        <label>
          Name
          <input
            className="sift-field"
            autoFocus
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="intro"
          />
        </label>
        <label>
          Subject, for a new message
          <input
            className="sift-field"
            value={subject}
            onChange={(e) => setSubject(e.target.value)}
            placeholder="Leave empty to keep yours"
          />
        </label>
        <label>
          Text
          <textarea
            className="sift-field"
            rows={8}
            value={body}
            onChange={(e) => setBody(e.target.value)}
            placeholder="Hi {first_name}, nice to meet you."
          />
        </label>
        <p>
          Sift fills in {SNIPPET_VARIABLES.join(', ')} when you insert it. Something in brackets, such as
          [amount], is a gap: it is selected for you, and the message isn’t sent before it is filled.
        </p>
        {error && <p role="alert">{error}</p>}
        <div>
          {editing && (
            <Button type="button" variant="ghost" onClick={() => void commit(others)}>
              Delete
            </Button>
          )}
          <span />
          <Button type="button" onClick={() => setEditing(null)}>
            Cancel
          </Button>
          <Button type="submit" variant="primary">
            Save snippet
          </Button>
        </div>
      </form>
    );
  }
  return (
    <div className="sift-form">
      <p>Type ; and a snippet’s name while writing, then press Enter to insert it.</p>
      {snippets.map((s) => (
        <button key={s.name} className="sift-snippet-row" onClick={() => open(s)}>
          <b>;{s.name}</b>
          <span>{s.body}</span>
        </button>
      ))}
      <div>
        <Button onClick={() => open()}>New snippet</Button>
      </div>
    </div>
  );
}
