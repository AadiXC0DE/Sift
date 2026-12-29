import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../../app/ipc/commands';
import type { AttachmentRef } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';

/** Attached on a phone or on the web, and not downloaded yet. */
export const isWaiting = (file: AttachmentRef): boolean => !file.path;

/** `files` with what has arrived since. What was removed meanwhile stays removed. */
export function withArrived(files: AttachmentRef[], here: AttachmentRef[]): AttachmentRef[] {
  const same = (a: AttachmentRef, b: AttachmentRef) =>
    a.gmail?.messageId === b.gmail?.messageId && a.gmail?.partId === b.gmail?.partId;
  return files.map((f) => (isWaiting(f) ? (here.find((h) => same(h, f)) ?? f) : f));
}

/**
 * Brings the files of a draft that was written somewhere else, as soon as it is
 * open. That is no edit: the draft stays the one Gmail has.
 */
export function useDraftFiles(
  localId: string,
  files: AttachmentRef[],
  change: (next: (files: AttachmentRef[]) => AttachmentRef[]) => void,
): { error: string | null; retry: () => void } {
  const [error, setError] = useState<string | null>(null);
  const running = useRef(false);
  const live = useRef(true);
  const apply = useRef(change);
  apply.current = change;
  const waiting = files.some(isWaiting);

  const start = useCallback(async () => {
    if (running.current) return;
    running.current = true;
    setError(null);
    try {
      const here = await api.drafts_files({ localId });
      if (live.current) apply.current((now) => withArrived(now, here));
    } catch (e) {
      if (live.current) setError(readSiftError(e).message);
    } finally {
      running.current = false;
    }
  }, [localId]);

  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  useEffect(() => {
    if (waiting) void start();
  }, [waiting, start]);
  return { error: waiting ? error : null, retry: () => void start() };
}
