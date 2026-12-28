import type { ThreadRow } from '../../app/ipc/types';
import { formatRowDate } from '../../lib/dates';
import { Swap, useCopied } from './Cards';
import type { FreshCode } from './ipc';
import { spaced } from './words';

/**
 * The code of a row, ready to be copied. Like the other controls of a row it
 * is drawn by the list, over the row: a button can't be inside an option of a
 * listbox. The row keeps the room for it, and both have the same shape, so the
 * button stands exactly there.
 */
export function RowCode({
  code,
  row,
  compact,
  lines,
  focused,
}: {
  code: FreshCode;
  row: ThreadRow;
  compact: boolean;
  lines: number;
  focused: boolean;
}) {
  const [copied, copy] = useCopied(code.code);
  const button = (
    <button
      type="button"
      className="sift-row-code num"
      aria-label={`Copy the code ${[...code.code].join(' ')} from ${code.from}`}
      title="Copy the code"
      tabIndex={focused ? 0 : -1}
      onClick={(e) => {
        e.stopPropagation();
        copy();
      }}
    >
      <Swap on={copied} from={spaced(code.code)} to="Copied" />
    </button>
  );
  const status = (
    <span className="sr-only" role="status">
      {copied && 'Copied'}
    </span>
  );
  if (compact)
    return (
      <div className="sift-row sift-row-over" data-density="compact">
        <span className="sift-row-from" />
        {button}
        <span className="sift-row-text" />
        {status}
      </div>
    );
  return (
    <div className="sift-row sift-row-over">
      <div className="sift-row-body">
        <div aria-hidden>
          <span className="sift-row-date num">{formatRowDate(row.lastMessageAt)}</span>
        </div>
        <div>
          <span className="sift-row-text" />
          {button}
        </div>
        {lines > 1 && (
          <div aria-hidden>
            <span className="sift-row-text">{'\u00a0'}</span>
          </div>
        )}
      </div>
      {status}
    </div>
  );
}

/** The room a row keeps for its code, and the words for it. */
export const RowCodeRoom = ({ code }: { code: string }) => (
  <>
    <span className="sr-only">Code {[...code].join(' ')}</span>
    {/* Not a span: a narrow list hides those that stand beside a line. */}
    <div className="sift-row-code num" aria-hidden>
      <Swap on={false} from={spaced(code)} to="Copied" />
    </div>
  </>
);
