import { formatMessageDate } from '../../lib/dates';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { useView } from '../../stores/viewStore';
import type { AiSource } from './ipc';

export const openSource = (s: AiSource): void =>
  useView.getState().setOpenThread({ accountId: s.accountId, threadId: s.threadId });

/** The mail an answer came from. */
export function Sources({ sources }: { sources: AiSource[] }) {
  const open = useView((s) => s.openThread?.threadId);
  if (!sources.length) return null;
  return (
    <ul className="sift-ai-rows">
      {sources.map((s) => (
        <li key={s.n}>
          <button aria-current={open === s.threadId || undefined} onClick={() => openSource(s)}>
            <b>{s.from}</b>
            <time className="num">{formatMessageDate(s.at)}</time>
            <small>
              {s.file && `${s.file} in `}
              {decodeRfc2047(s.subject) || '(No subject)'}
            </small>
          </button>
        </li>
      ))}
    </ul>
  );
}
