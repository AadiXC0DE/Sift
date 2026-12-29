import { create } from 'zustand';
import { readSiftError } from '../../lib/siftError';
import { useUi } from '../../stores/uiStore';
import { listFiles, placeOf, type FileKind, type MailFile } from './ipc';

interface FilesState {
  scope: string;
  kind: FileKind | null;
  text: string;
  /** Nothing yet while the first page is on its way. */
  files: MailFile[] | null;
  more: boolean;
  loading: boolean;
  error: string | null;
  /** The file the keys are at. */
  current: string | null;
  top: number;
}

const start: FilesState = {
  scope: '',
  kind: null,
  text: '',
  files: null,
  more: false,
  loading: false,
  error: null,
  current: null,
  top: 0,
};

/** Kept while a conversation is read full width, which takes the list away. */
export const useFiles = create<FilesState>(() => start);
useUi.subscribe((ui, before) => {
  if (before.utility !== 'files' || ui.utility === 'files') return;
  request++;
  useFiles.setState(start);
});

// Only the newest request counts, so a slow answer never replaces a later one.
let request = 0;

/** From the top, and as far down as the list already goes. */
export async function loadFiles(accountIds: string[], atLeast = 1): Promise<void> {
  const own = ++request;
  const { kind, text } = useFiles.getState();
  useFiles.setState({ loading: true });
  try {
    const files: MailFile[] = [];
    let more = true;
    // An empty list asks too: what it waits for can have come.
    while (more && files.length < Math.max(1, atLeast)) {
      const last = files.at(-1);
      const page = await listFiles({ accountIds, kind, text, after: last ? placeOf(last) : null });
      if (own !== request) return;
      files.push(...page.files);
      more = page.more && page.files.length > 0;
    }
    useFiles.setState({ files, more, loading: false, error: null });
  } catch (e) {
    if (own === request) useFiles.setState({ loading: false, error: readSiftError(e).message });
  }
}

export async function loadMore(accountIds: string[]): Promise<void> {
  const { files, more, loading, error, kind, text } = useFiles.getState();
  const last = files?.at(-1);
  if (!last || !more || loading || error) return;
  const own = ++request;
  useFiles.setState({ loading: true });
  try {
    const page = await listFiles({ accountIds, kind, text, after: placeOf(last) });
    if (own !== request) return;
    useFiles.setState({ files: [...files!, ...page.files], more: page.more, loading: false });
  } catch (e) {
    if (own === request) useFiles.setState({ loading: false, error: readSiftError(e).message });
  }
}
