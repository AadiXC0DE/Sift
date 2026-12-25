import { Fragment } from 'react';
import { readAnswer, type AnswerLine, type Piece } from './answer';
import type { AiSource } from './ipc';

/** A model's answer as plain text, with citations as buttons to the mail. */
export function AnswerText({
  text,
  sources = [],
  onSource,
  asks: asksTitle = 'Waiting for you',
  named = false,
}: {
  /** Call a source by its sender or file instead of its number. */
  named?: boolean;
  text: string;
  sources?: AiSource[];
  onSource?: (source: AiSource) => void;
  /** The heading over what the user has to do. */
  asks?: string;
}) {
  const lines = readAnswer(text);
  const of = (kind: AnswerLine['kind']) => lines.filter((l) => l.kind === kind);
  const show = (pieces: Piece[]) =>
    pieces.map((piece, i) =>
      typeof piece === 'string' ? (
        <Fragment key={i}>{piece}</Fragment>
      ) : (
        piece.cite.map((n) => {
          // A number Sift did not hand out points nowhere, so it is not shown.
          const source = sources.find((s) => s.n === n);
          return source ? (
            <Fragment key={`${i}-${n}`}>
              {' '}
              <button
                className={named ? 'sift-cite' : 'sift-cite num'}
                title={`${source.from}: ${source.file ?? source.subject}`}
                aria-label={`Open message ${n}, from ${source.from}${source.file ? `, with ${source.file}` : ''}`}
                onClick={() => onSource?.(source)}
              >
                {named ? (source.file ?? source.from.split(/[\s@]/)[0]) : n}
              </button>
            </Fragment>
          ) : null;
        })
      ),
    );
  const asks = of('ask');
  const items = of('item');
  return (
    <div className="sift-answer">
      {of('text').map((line, i) => (
        <p key={i}>{show(line.pieces)}</p>
      ))}
      {items.length > 0 && (
        <ul>
          {items.map((line, i) => (
            <li key={i}>{show(line.pieces)}</li>
          ))}
        </ul>
      )}
      {asks.length > 0 && (
        <>
          <h3>{asksTitle}</h3>
          <ul>
            {asks.map((line, i) => (
              <li key={i}>{show(line.pieces)}</li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}
