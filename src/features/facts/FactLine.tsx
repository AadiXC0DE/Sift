import { Mail, Paperclip } from 'lucide-react';
import { formatMessageDate } from '../../lib/dates';
import { useView } from '../../stores/viewStore';
import { Popover } from '../../ui/Popover';
import { Spinner } from '../../ui/Spinner';
import type { AiFact } from '../ai/ipc';
import { byOrigin, nameOf, passagesOf, piecesOf, type Origin } from './facts';
import '../../styles/facts.css';

/**
 * Where a text has its facts from: each message and file once, with the words
 * it rests on behind a click. The user reads this before pressing Send.
 */
export function FactLine({ facts, searches = [] }: { facts: AiFact[]; searches?: string[] }) {
  if (searches.length) {
    return (
      <div className="sift-facts" role="status">
        <Spinner size={12} />
        <span>
          Looking in your mail for <q>{searches[0].replace(/\b\w+:/g, '')}</q>
        </span>
      </div>
    );
  }
  if (!facts.length) return null;
  return (
    <div className="sift-facts" role="group" aria-label="From your mail">
      <span>From your mail</span>
      {byOrigin(facts).map((origin) => (
        <Source key={`${origin.source.messageId}:${origin.source.file ?? ''}`} origin={origin} />
      ))}
    </div>
  );
}

function Source({ origin: { source, facts } }: { origin: Origin }) {
  const unsure = facts.some((f) => !f.sure);
  return (
    <Popover
      trigger={
        <button type="button" data-check={unsure}>
          {source.file ? <Paperclip size={12} aria-hidden /> : <Mail size={12} aria-hidden />}
          <b>{nameOf(source)}</b>
          <small>{unsure ? 'Check this' : source.from}</small>
        </button>
      }
    >
      <div className="sift-fact-source">
        <header>
          <b>{source.from}</b>
          <time className="num">{formatMessageDate(source.at)}</time>
          <span>{nameOf(source)}</span>
        </header>
        {passagesOf(facts).map((passage) => {
          const missing = passage.facts.filter((f) => !f.sure);
          return (
            <figure key={passage.said}>
              {passage.said && (
                <blockquote>
                  {piecesOf(passage.said, passage.facts).map((piece, i) =>
                    typeof piece === 'string' ? piece : <mark key={i}>{piece.fact.text}</mark>,
                  )}
                </blockquote>
              )}
              {missing.length > 0 && (
                <figcaption>
                  The text says {missing.map((f) => `“${f.text}”`).join(' and ')}. This message doesn’t say it
                  like that, so check it before you send.
                </figcaption>
              )}
            </figure>
          );
        })}
        <button
          type="button"
          className="sift-link"
          onClick={() =>
            useView.getState().setOpenThread({ accountId: source.accountId, threadId: source.threadId })
          }
        >
          Open the message
        </button>
      </div>
    </Popover>
  );
}
