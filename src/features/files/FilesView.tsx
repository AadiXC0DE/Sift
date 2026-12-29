import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import { Download, ExternalLink, Eye, File, Files, Image, Search, X } from 'lucide-react';
import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import { on } from '../../app/ipc/events';
import type { AttachmentMeta } from '../../app/ipc/types';
import { useKeymap } from '../../keymap/engine';
import { formatBytes } from '../../lib/bytes';
import { formatRowDate } from '../../lib/dates';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { readSiftError } from '../../lib/siftError';
import { Button } from '../../ui/Button';
import { EmptyState } from '../../ui/EmptyState';
import { IconButton } from '../../ui/IconButton';
import { Skeleton } from '../../ui/Skeleton';
import { AttachmentPreview, previewKind } from '../thread-view/AttachmentPreview';
import { attachmentName } from '../thread-view/AttachmentStrip';
import { openMessage } from '../thread-view/showMessage';
import type { FileKind, MailFile } from './ipc';
import { loadFiles, loadMore, useFiles } from './store';
import '../../styles/files.css';
import { byMonth, fileKey, splitName, tileText, whoText } from './words';

const KINDS: { kind: FileKind | null; label: string }[] = [
  { kind: null, label: 'All' },
  { kind: 'pdf', label: 'PDFs' },
  { kind: 'picture', label: 'Pictures' },
  { kind: 'document', label: 'Documents' },
  { kind: 'sheet', label: 'Sheets' },
  { kind: 'other', label: 'Other' },
];
const ROW = 56;
const HEADING = 36;
/** Rows before the end at which the next page is asked for. */
const AHEAD = 30;

const metaOf = (f: MailFile): AttachmentMeta => ({
  id: f.attachmentId,
  filename: f.name && decodeRfc2047(f.name),
  mime: f.mime,
  size: f.size,
  isInline: false,
  downloaded: false,
});
const nameOf = (f: MailFile): string => attachmentName(metaOf(f));

/** Every file people sent, and every one the user sent, newest first. */
export function FilesView({ accountIds, onClose }: { accountIds: string[]; onClose: () => void }) {
  const { files, kind, text, more, loading, error, current } = useFiles();
  const [typed, setTyped] = useState(text);
  const [preview, setPreview] = useState<MailFile | null>(null);
  const field = useRef<HTMLInputElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const scope = accountIds.join(' ');
  const latest = useRef(accountIds);
  latest.current = accountIds;

  // What was there is shown at once, and then looked up again.
  useEffect(() => {
    const { scope: before, files: had } = useFiles.getState();
    if (before !== scope) useFiles.setState({ scope, files: null, current: null, top: 0 });
    void loadFiles(latest.current, before === scope ? had?.length : 1);
  }, [scope]);
  const search = useCallback((change: { kind?: FileKind | null; text?: string }) => {
    useFiles.setState({ ...change, current: null, top: 0 });
    if (scroller.current) scroller.current.scrollTop = 0;
    void loadFiles(latest.current);
  }, []);
  useEffect(() => {
    if (typed.trim() === useFiles.getState().text) return;
    const timer = window.setTimeout(() => search({ text: typed.trim() }), 120);
    return () => window.clearTimeout(timer);
  }, [typed, search]);

  // Mail that comes in or is thrown away takes its files with it.
  useEffect(() => {
    let live = true;
    let timer = 0;
    let off = () => {};
    on('store:threads', () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(() => void loadFiles(latest.current, useFiles.getState().files?.length), 600);
    })
      .then((stop) => (live ? (off = stop) : stop()))
      .catch(() => {});
    const focus = () => field.current?.focus();
    document.addEventListener('sift:focus-search', focus);
    return () => {
      live = false;
      window.clearTimeout(timer);
      off();
      document.removeEventListener('sift:focus-search', focus);
    };
  }, []);

  const lines = useMemo(() => byMonth(files ?? [], Date.now()), [files]);
  const virtual = useVirtualizer({
    count: lines.length,
    getScrollElement: () => scroller.current,
    estimateSize: (i) => ('heading' in lines[i] ? HEADING : ROW),
    getItemKey: (i) => {
      const line = lines[i];
      return 'heading' in line ? line.heading : fileKey(line.file);
    },
    overscan: 8,
    initialOffset: useFiles.getState().top,
  });
  // A heading and a row differ in height, and lines move when the list changes.
  useLayoutEffect(() => virtual.measure(), [lines, virtual]);
  const shown = virtual.getVirtualItems();
  const end = shown.at(-1)?.index ?? 0;
  useEffect(() => {
    if (more && !loading && end >= lines.length - AHEAD) void loadMore(latest.current);
  }, [end, more, loading, lines.length]);

  const open = (f: MailFile) => {
    useFiles.setState({ current: fileKey(f) });
    openMessage(f);
  };
  const focusRow = (key: string) => {
    // The row can be on its way in, when the list had to scroll to it.
    const find = (tries: number) => {
      const row = scroller.current?.querySelector<HTMLElement>(`[data-file="${CSS.escape(key)}"] > button`);
      if (row) row.focus({ preventScroll: true });
      else if (tries > 0) requestAnimationFrame(() => find(tries - 1));
    };
    find(5);
  };
  const step = (by: number) => {
    if (!files?.length) return;
    const from = files.findIndex((f) => fileKey(f) === current);
    const to = from < 0 ? 0 : Math.max(0, Math.min(files.length - 1, from + by));
    const key = fileKey(files[to]);
    useFiles.setState({ current: key });
    // The first file brings its month into view with it.
    virtual.scrollToIndex(to === 0 ? 0 : lines.findIndex((l) => 'file' in l && l.index === to));
    focusRow(key);
  };
  useKeymap('list', {
    focusNext: () => step(1),
    focusPrev: () => step(-1),
    open: () => {
      const file = files?.find((f) => fileKey(f) === current);
      if (file) open(file);
    },
  });

  const clear = () => {
    setTyped('');
    search({ text: '', kind: null });
    field.current?.focus();
  };
  const narrowed = text !== '' || kind !== null;
  return (
    <div className="sift-ai-view sift-files">
      <header>
        <h2>Files</h2>
        <IconButton tip="Close" size="sm" onClick={onClose}>
          <X size={16} />
        </IconButton>
      </header>
      <div className="sift-files-search">
        <label>
          <Search size={14} aria-hidden />
          <input
            ref={field}
            type="text"
            value={typed}
            placeholder="File name or person"
            aria-label="Search files"
            spellCheck={false}
            onChange={(e) => setTyped(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing) return;
              if (e.key === 'ArrowDown') {
                e.preventDefault();
                step(current ? 0 : 1);
              } else if (e.key === 'Enter' && files?.length && typed.trim() === text) {
                e.preventDefault();
                open(files[0]);
              } else if (e.key === 'Escape') {
                if (typed) setTyped('');
                else field.current?.blur();
              }
            }}
          />
          {typed && (
            <button type="button" aria-label="Clear search" onClick={() => setTyped('')}>
              <X size={13} />
            </button>
          )}
        </label>
        <div role="group" aria-label="Kind of file">
          {KINDS.map((k) => (
            <button key={k.label} aria-pressed={k.kind === kind} onClick={() => search({ kind: k.kind })}>
              {k.label}
            </button>
          ))}
        </div>
      </div>
      {error && (
        <div className="sift-files-error" role="alert">
          <p>{error}</p>
          <Button size="sm" onClick={() => void loadFiles(accountIds, files?.length)}>
            Try again
          </Button>
        </div>
      )}
      {files === null && !error && <Waiting />}
      {files?.length === 0 && !error && (
        <div className="sift-files-none">
          {narrowed ? (
            <>
              <EmptyState line="No files match" sub="Try part of the name, or who sent it." />
              <Button size="sm" onClick={clear}>
                Show all files
              </Button>
            </>
          ) : (
            <EmptyState
              icon={<Files size={20} strokeWidth={1.5} />}
              line="No files yet"
              sub="What people attach to their mail is listed here."
            />
          )}
        </div>
      )}
      <div
        ref={scroller}
        className="sift-files-scroll"
        hidden={!files?.length}
        onScroll={(e) => (useFiles.getState().top = e.currentTarget.scrollTop)}
      >
        <div style={{ height: virtual.getTotalSize() }}>
          {shown.map(({ index, key, start, size }) => {
            const line = lines[index];
            const style = { transform: `translateY(${start}px)`, height: size };
            return 'heading' in line ? (
              <h3 key={key} style={style}>
                {line.heading}
              </h3>
            ) : (
              <Row
                key={key}
                file={line.file}
                style={style}
                current={fileKey(line.file) === current}
                onOpen={open}
                onPreview={setPreview}
              />
            );
          })}
        </div>
      </div>
      {preview && (
        <AttachmentPreview
          accountId={preview.accountId}
          messageId={preview.messageId}
          attachment={metaOf(preview)}
          name={nameOf(preview)}
          onClose={() => {
            setPreview(null);
            focusRow(fileKey(preview));
          }}
          onOpenInApp={() => void openInApp(preview)}
        />
      )}
      <span className="sr-only" role="status">
        {narrowed && files && !loading ? `${files.length}${more ? ' or more' : ''} files` : ''}
      </span>
    </div>
  );
}

async function openInApp({ accountId, attachmentId }: MailFile): Promise<void> {
  try {
    await api.attachments_open({ accountId, attachmentId });
  } catch (e) {
    toast.error(readSiftError(e).message);
  }
}

async function save(f: MailFile): Promise<void> {
  try {
    const saved = await api.attachments_save_as({ accountId: f.accountId, attachmentId: f.attachmentId });
    if (saved?.path) toast.success(`Saved ${nameOf(f)}`);
  } catch (e) {
    // A save dialog that was closed is not a fault.
    const { message } = readSiftError(e);
    if (!/cancel/i.test(message)) toast.error(message);
  }
}

function Row({
  file: f,
  style,
  current,
  onOpen,
  onPreview,
}: {
  file: MailFile;
  style: React.CSSProperties;
  current: boolean;
  onOpen: (f: MailFile) => void;
  onPreview: (f: MailFile) => void;
}) {
  const [busy, setBusy] = useState(false);
  const name = nameOf(f);
  const [stem, ending] = splitName(name);
  const letters = tileText(name);
  const run = (work: Promise<void>) => {
    setBusy(true);
    void work.finally(() => setBusy(false));
  };
  return (
    <div className="sift-file" data-file={fileKey(f)} data-current={current || undefined} style={style}>
      <button
        title={name}
        aria-current={current || undefined}
        aria-keyshortcuts="Space"
        onClick={() => onOpen(f)}
        onKeyDown={(e) => {
          if (e.key !== ' ') return;
          e.preventDefault();
          onPreview(f);
        }}
      >
        <i data-kind={f.kind} aria-hidden>
          {f.kind === 'picture' ? <Image size={17} strokeWidth={1.7} /> : letters || <File size={17} />}
        </i>
        <b>
          <span>{stem}</span>
          {ending}
        </b>
        <time>{formatRowDate(f.at)}</time>
        <small>
          {whoText(f)}
          {f.subject && <span> · {decodeRfc2047(f.subject)}</span>}
        </small>
        <small className="num">{f.size > 0 && formatBytes(f.size)}</small>
      </button>
      <div data-busy={busy || undefined}>
        {previewKind(f.mime) ? (
          <IconButton tip={`Preview ${name}`} size="sm" onClick={() => onPreview(f)}>
            <Eye size={15} />
          </IconButton>
        ) : (
          <IconButton tip={`Open ${name}`} size="sm" disabled={busy} onClick={() => run(openInApp(f))}>
            <ExternalLink size={15} />
          </IconButton>
        )}
        <IconButton tip={`Save ${name}`} size="sm" disabled={busy} onClick={() => run(save(f))}>
          <Download size={15} />
        </IconButton>
      </div>
    </div>
  );
}

/** The shape of the rows, for the moment before the first ones are there. */
function Waiting() {
  return (
    <div className="sift-files-waiting" role="status" aria-label="Loading files">
      {[62, 44, 70, 52, 38, 58].map((w) => (
        <div key={w}>
          <Skeleton h={36} w={36} />
          <div>
            <Skeleton h={11} w={`${w}%`} />
            <Skeleton h={9} w={`${w * 0.7}%`} />
          </div>
        </div>
      ))}
    </div>
  );
}
