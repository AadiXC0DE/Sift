import { useState } from 'react';
import { Copy, Minus, Plus } from 'lucide-react';
import { toast } from 'sonner';
import { formatMessageDate } from '../../lib/dates';
import { useView } from '../../stores/viewStore';
import type { AiSource, Ledger } from '../ai/ipc';
import { openSource } from '../ai/Sources';
import { asCells, dayText, money, sums } from './ledger';

const sourceTitle = (s: AiSource) => `${s.from}, ${formatMessageDate(s.at)}: ${s.subject}`;

/**
 * The answer to a question about many messages: a line for each thing, the
 * message it is from behind it, and a sum of the lines that are left in.
 */
export function LedgerList({ ledger }: { ledger: Ledger }) {
  const [out, setOut] = useState(
    () => new Set(ledger.lines.flatMap((l, i) => (l.out || !l.sure ? [i] : []))),
  );
  const open = useView((s) => s.openThread?.threadId);
  const left = ledger.lines.filter((_, i) => !out.has(i));
  const totals = ledger.sum ? sums(left) : [];
  const toggle = (i: number) =>
    setOut((all) => {
      const next = new Set(all);
      if (!next.delete(i)) next.add(i);
      return next;
    });
  const copy = () =>
    void navigator.clipboard.writeText(asCells(left)).then(
      () => toast('Copied. Paste it into a spreadsheet.'),
      () => toast.error('This couldn’t be copied.'),
    );
  return (
    <div className="sift-ledger">
      <header>
        <h3>{ledger.title || 'From your mail'}</h3>
        <p aria-live="polite">
          {totals.map((t) => (
            <b key={t.currency} className="num">
              {money(t.total, t.currency)}
            </b>
          ))}
          <span className="num">{left.length === 1 ? '1 item' : `${left.length} items`}</span>
        </p>
      </header>
      <ul>
        {ledger.lines.map((line, i) => {
          const isOut = out.has(i);
          const why = line.out || (!line.sure ? 'Check the amount' : '');
          return (
            <li key={`${line.source.messageId}:${i}`} data-out={isOut || undefined}>
              <button
                className="sift-ledger-line"
                aria-current={open === line.source.threadId || undefined}
                title={sourceTitle(line.source)}
                onClick={() => openSource(line.source)}
              >
                <span>{line.what}</span>
                {line.amount !== undefined && (
                  <span className="num">{money(line.amount, line.currency ?? '')}</span>
                )}
                <small>
                  <span className="num">{dayText(line.day)}</span>
                  {line.who && ` · ${line.who}`}
                  {line.also?.length ? ` · ${line.also.length + 1} messages` : ''}
                </small>
                {why && <small data-why>{why}</small>}
              </button>
              <button
                className="sift-ledger-out"
                aria-label={`${isOut ? 'Count' : 'Leave out'} ${line.what}`}
                title={isOut ? 'Count this' : 'Leave this out'}
                onClick={() => toggle(i)}
              >
                {isOut ? <Plus size={14} aria-hidden /> : <Minus size={14} aria-hidden />}
              </button>
            </li>
          );
        })}
      </ul>
      <button className="sift-link" onClick={copy}>
        <Copy size={13} aria-hidden /> Copy for a spreadsheet
      </button>
    </div>
  );
}
