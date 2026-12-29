import { useEffect, useState } from 'react';
import { Plus, X } from 'lucide-react';
import { on } from '../../app/ipc/events';
import { IconButton } from '../../ui/IconButton';
import { lessons, type Lesson } from './ipc';

const MOST = 140;

/** What Sift learned about how the user writes: a list to read, change and add to. */
export function Lessons({ learning }: { learning: boolean }) {
  const [all, setAll] = useState<Lesson[] | null>(null);
  const [adding, setAdding] = useState(false);
  useEffect(() => {
    let live = true;
    let off = () => {};
    const load = () =>
      void lessons.list().then(
        (found) => live && setAll(found),
        () => {},
      );
    load();
    on('lessons:changed', load)
      .then((unlisten) => (live ? (off = unlisten) : unlisten()))
      .catch(() => {});
    return () => {
      live = false;
      off();
    };
  }, []);
  const put = (id: number | null, text: string) => {
    setAdding(false);
    void lessons.put(id, text).then(setAll, () => {});
  };
  if (!all) return null;
  return (
    <div className="sift-lessons" role="group" aria-label="What Sift learned about how you write">
      {all.length > 0 && (
        <ul>
          {all.map((lesson) => (
            <li key={`${lesson.id}:${lesson.text}`}>
              <input
                className="sift-field"
                defaultValue={lesson.text}
                maxLength={MOST}
                aria-label="Learned"
                onBlur={(e) => e.target.value.trim() !== lesson.text && put(lesson.id, e.target.value)}
                onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
              />
              <IconButton tip={`Remove “${lesson.text}”`} size="sm" onClick={() => put(lesson.id, '')}>
                <X size={14} />
              </IconButton>
            </li>
          ))}
        </ul>
      )}
      {all.length === 0 && !adding && learning && <p>Nothing learned yet.</p>}
      {adding ? (
        <input
          className="sift-field"
          autoFocus
          maxLength={MOST}
          aria-label="Something about how you write"
          placeholder="Never start with “I hope you’re well”"
          onBlur={(e) => put(null, e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') e.currentTarget.blur();
          }}
        />
      ) : (
        <button type="button" className="sift-link" onClick={() => setAdding(true)}>
          <Plus size={14} aria-hidden /> Add one yourself
        </button>
      )}
    </div>
  );
}
