import { Avatar } from '../../ui/Avatar';
import { recipientsLabel } from '../../lib/names';
import { useSettings } from '../../stores/settingsStore';
import { useView } from '../../stores/viewStore';
import type { OnTheWay } from '../../app/ipc/types';
import { rowHeightForDensity } from '../thread-list/rowHeight';
import { readerId, undoSend, useOnTheWay } from './onTheWay';

export const stateWord = (row: OnTheWay): string => (row.state === 'sent' ? 'Just now' : 'Sending…');

/** Above the list of sent mail: what was sent a moment ago. */
export function OnTheWayRows({ accountIds }: { accountIds: string[] }) {
  const rows = useOnTheWay((s) => s.rows).filter((r) => accountIds.includes(r.accountId));
  if (!rows.length) return null;
  return (
    <div role="group" aria-label="Just sent" className="sift-on-the-way">
      {rows.map((r) => (
        <Row key={r.localId} row={r} />
      ))}
    </div>
  );
}

function Row({ row }: { row: OnTheWay }) {
  const { avatarsInList, density, snippetLines } = useSettings((s) => s.settings);
  const compact = density === 'compact';
  const open = useView((s) => s.openThread?.threadId === (row.threadId ?? readerId(row.localId)));
  const to = [...row.to, ...row.cc];
  const people = <span className="sift-row-from">{recipientsLabel(to, []) ?? 'To nobody'}</span>;
  const text = (
    <span className="sift-row-text">
      <b>{row.subject || '(No subject)'}</b> {snippetLines > 0 && row.snippet}
    </span>
  );
  const state = (
    <span className="sift-row-date" aria-live="polite">
      {stateWord(row)}
    </span>
  );
  const undo = row.state === 'waiting' && (
    <button className="sift-text-btn" onClick={() => void undoSend(row.opId)}>
      Undo
    </button>
  );
  return (
    <div
      className="sift-row"
      data-density={density}
      data-testid={`on-the-way-${row.localId}`}
      style={{
        height: rowHeightForDensity(density, snippetLines),
        background: open ? 'var(--bg-row-focus)' : undefined,
      }}
    >
      <button
        className="sift-row-open"
        aria-label={`Open ${row.subject || 'the message'}`}
        onClick={() =>
          useView
            .getState()
            .setOpenThread({ accountId: row.accountId, threadId: row.threadId ?? readerId(row.localId) })
        }
      />
      {avatarsInList && !compact && <Avatar email={to[0]?.e ?? '?'} name={to[0]?.n} size={30} />}
      {compact ? (
        <>
          {people}
          {text}
          {undo}
          {state}
        </>
      ) : (
        <div className="sift-row-body">
          <div>
            {people}
            {state}
          </div>
          <div>
            {text}
            {undo}
          </div>
        </div>
      )}
    </div>
  );
}
