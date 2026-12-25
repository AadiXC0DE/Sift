import { useCallback, useEffect, useRef, useState } from 'react';
import { readSiftError } from '../../lib/siftError';
import { people, type Person } from './ipc';

const PAUSE_MS = 400;

/** Saves on their way, so a card opened again never shows an older note. */
const saving = new Set<Promise<unknown>>();
export const notesSaved = (): Promise<unknown> => Promise.allSettled([...saving]);

/** The note about a person, saved while it is written and when the card closes. */
export function useNote(person: Person) {
  const [note, setNote] = useState(person.note);
  const [error, setError] = useState<string | null>(null);
  const state = useRef({
    note: person.note,
    saved: person.note,
    addresses: [person.email, ...person.others],
  });
  const timer = useRef(0);

  /** Resolves when what is on screen is stored. False when it could not be. */
  const save = useCallback(async (): Promise<boolean> => {
    window.clearTimeout(timer.current);
    const { note, saved, addresses } = state.current;
    if (note === saved) return true;
    state.current.saved = note;
    const write = people.setNote(addresses, note);
    saving.add(write);
    try {
      await write;
      setError(null);
      return true;
    } catch (e) {
      state.current.saved = saved;
      setError(readSiftError(e).message);
      return false;
    } finally {
      saving.delete(write);
    }
  }, []);

  const change = useCallback(
    (next: string) => {
      state.current.note = next;
      setNote(next);
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => void save(), PAUSE_MS);
    },
    [save],
  );

  useEffect(() => () => void save(), [save]);
  return { note, change, save, error };
}
