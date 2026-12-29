import { Paperclip, X } from 'lucide-react';
import { fileTile } from '../../lib/fileKind';
import { Spinner } from '../../ui/Spinner';

/** A file of the message being written, as it looks in one that is read. */
export function FileTile({
  name,
  note,
  busy = false,
  disabled,
  onRemove,
}: {
  name: string;
  note: string;
  busy?: boolean;
  disabled?: boolean;
  onRemove?: () => void;
}) {
  const { kind, text } = fileTile(name);
  return (
    <div className="sift-attachment sift-compose-file" aria-busy={busy || undefined} title={name}>
      <i data-kind={kind} aria-hidden>
        {busy ? <Spinner size={14} /> : text || <Paperclip size={15} />}
      </i>
      <span className="sift-attachment-name">
        <b>{name}</b>
        <small className="num">{note}</small>
      </span>
      {onRemove && (
        <button type="button" onClick={onRemove} disabled={disabled} aria-label={`Remove ${name}`}>
          <X size={14} />
        </button>
      )}
    </div>
  );
}
