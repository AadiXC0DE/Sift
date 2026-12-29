import { useEffect, useState } from 'react';
import { Trash2 } from 'lucide-react';
import { toast } from 'sonner';
import { DRAFT_DISCARDED } from '../compose/draftQueue';
import { api } from '../../app/ipc/commands';
import { on } from '../../app/ipc/events';
import type { Draft, MessageMeta } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { useUi } from '../../stores/uiStore';
import { Avatar } from '../../ui/Avatar';
import { ownWords } from '../compose/plainText';
import { formatInZone, timezoneName } from '../mail-utilities/time';

/** A draft with files is not taken over from Gmail; a new one is, within moments. */
const NOT_NEW_MS = 2 * 60_000;

/**
 * Answers in this conversation that were begun and not sent. They stand below
 * its messages and never look like one of them.
 */
export function ThreadDrafts({
  accountId,
  threadId,
  inGmail,
}: {
  accountId: string;
  threadId: string;
  /** The drafts Gmail has in this conversation. */
  inGmail: MessageMeta[];
}) {
  const [drafts, setDrafts] = useState<Draft[]>([]);
  const known = inGmail.map((m) => m.id).join();
  useEffect(() => {
    let ended = false;
    let off = () => {};
    const load = () =>
      void api
        .drafts_of_thread({ accountId, threadId })
        .then((found) => !ended && setDrafts(found))
        .catch(() => {});
    load();
    void on('store:drafts', load)
      .then((stop) => (ended ? stop() : (off = stop)))
      .catch(() => {});
    return () => {
      ended = true;
      off();
    };
  }, [accountId, threadId, known]);

  const discard = async (draft: Draft) => {
    setDrafts((all) => all.filter((d) => d.localId !== draft.localId));
    try {
      await api.drafts_delete(draft.localId);
      document.dispatchEvent(new CustomEvent(DRAFT_DISCARDED));
    } catch (e) {
      setDrafts((all) => [...all, draft]);
      toast.error(readSiftError(e).message);
    }
  };
  const elsewhere = inGmail.filter(
    (m) =>
      m.hasAttachments &&
      Date.now() - m.internalDate > NOT_NEW_MS &&
      !drafts.some((d) => d.remoteMessageId === m.id),
  );
  return (
    <>
      {drafts.map((d) => (
        <div key={d.localId} className="sift-message sift-draft" data-testid={`draft-${d.localId}`}>
          <div className="sift-message-top">
            <button
              className="sift-message-head"
              onClick={() => useUi.getState().setCompose({ mode: d.mode || 'reply', draftId: d.localId })}
            >
              <Avatar email={d.fromEmail ?? '?'} size={32} />
              <span className="sift-message-from">
                <span>
                  {d.scheduledAt
                    ? `Scheduled for ${formatInZone(d.scheduledAt, d.scheduledTimezone || timezoneName())}`
                    : 'Draft'}
                </span>
                <small>{ownWords(d.bodyHtml) || 'Nothing written yet'}</small>
              </span>
            </button>
            {!d.scheduledAt && (
              <button
                className="sift-tool"
                title="Discard draft"
                aria-label="Discard draft"
                onClick={() => void discard(d)}
              >
                <Trash2 size={16} />
              </button>
            )}
          </div>
        </div>
      ))}
      {elsewhere.map((m) => (
        <div key={m.id} className="sift-message sift-draft">
          <div className="sift-message-head">
            <Avatar email={m.from.e} name={m.from.n} size={32} />
            <span className="sift-message-from">
              <span>Draft</span>
              <small>{m.snippet}</small>
            </span>
            <button
              className="sift-text-btn"
              onClick={() => void api.app_open_url(`https://mail.google.com/mail/u/0/#drafts/${m.id}`)}
            >
              Finish in Gmail
            </button>
          </div>
        </div>
      ))}
    </>
  );
}
