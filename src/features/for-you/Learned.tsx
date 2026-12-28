import { useEffect, useState } from 'react';
import { on } from '../../app/ipc/events';
import { useUi } from '../../stores/uiStore';
import { lessons, type Lesson } from '../ai/ipc';

/**
 * What Sift has just learned from the user's changes, said once. It is in use
 * from now on, so it can be taken back here.
 */
export function Learned() {
  const [all, setAll] = useState<Lesson[]>([]);
  useEffect(() => {
    let live = true;
    let off = () => {};
    const load = () =>
      void lessons.list().then(
        (found) => live && setAll(found.filter((l) => !l.seen)),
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
  if (!all.length) return null;
  return (
    <section aria-label="Learned from your changes">
      <h3>Learned from your changes</h3>
      <ul className="sift-for-you-tidy">
        {all.map((lesson) => (
          <li key={lesson.id}>
            <span>{lesson.text}</span>
            <button
              className="sift-link"
              aria-label={`Not right: ${lesson.text}`}
              onClick={() => {
                setAll((rest) => rest.filter((l) => l !== lesson));
                void lessons.put(lesson.id, '').catch(() => {});
              }}
            >
              Not right
            </button>
          </li>
        ))}
      </ul>
      <div className="sift-for-you-tidy-do">
        <button
          className="sift-link"
          onClick={() => {
            setAll([]);
            void lessons.seen().catch(() => {});
          }}
        >
          Good
        </button>
        <button className="sift-link" onClick={() => useUi.getState().openSettings('AI')}>
          See all
        </button>
      </div>
    </section>
  );
}
