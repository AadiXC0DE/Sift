import { useMemo } from 'react';
import { Archive, Clock, FolderInput, MailOpen, Star, Tag, Trash2, X } from 'lucide-react';
import { useKeymapStore } from '../../keymap/keymapStore';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { useSelection } from '../../stores/selectionStore';
import { Avatar } from '../../ui/Avatar';
import { Kbd } from '../../ui/Kbd';
import { listRows, openListPicker, runMailCommand } from '../thread-list/listCommands';
import { rowKey } from '../thread-list/threadWindow';
import '../../styles/today.css';

const SHOWN = 6;

const ACTIONS = [
  { label: 'Archive', icon: Archive, key: 'list:archive', run: () => runMailCommand('archive', 'list') },
  { label: 'Trash', icon: Trash2, key: 'list:trash', run: () => runMailCommand('trash', 'list') },
  {
    label: 'Mark as read',
    icon: MailOpen,
    key: 'list:markRead',
    run: () => runMailCommand('markRead', 'list'),
  },
  { label: 'Star', icon: Star, key: 'list:star', run: () => runMailCommand('star', 'list') },
  { label: 'Snooze', icon: Clock, key: 'list:snooze', run: () => openListPicker('snooze') },
  { label: 'Label', icon: Tag, key: 'list:label', run: () => openListPicker('label') },
  { label: 'Move to…', icon: FolderInput, key: 'list:move', run: () => openListPicker('move') },
];

/** Several conversations are chosen: which ones, and what can be done with them. */
export function BulkPane() {
  const selected = useSelection((s) => s.selectedIds);
  const { toggle, clearSelection } = useSelection.getState();
  const keymap = useKeymapStore((s) => s.keymap);
  const rows = useMemo(() => listRows().filter((r) => selected.has(rowKey(r))), [selected]);
  const shown = rows.slice(0, SHOWN);
  const more = selected.size - shown.length;
  return (
    <div className="sift-bulk">
      <header>
        <h1>
          <span className="num">{selected.size}</span> conversations selected
        </h1>
        <button className="sift-text-btn" onClick={clearSelection}>
          Clear
        </button>
      </header>
      <div className="sift-bulk-actions" role="group" aria-label="With the selected conversations">
        {ACTIONS.map(({ label, icon: Icon, key, run }) => (
          <button key={label} onClick={() => void run()}>
            <Icon size={16} strokeWidth={1.6} />
            <span>{label}</span>
            {keymap[key]?.[0] && <Kbd>{keymap[key][0]}</Kbd>}
          </button>
        ))}
      </div>
      <ul>
        {shown.map((r) => {
          const from = r.participants[0];
          return (
            <li key={rowKey(r)}>
              <Avatar email={from?.e ?? ''} name={from?.n} face={r.face} />
              <span>
                <b>{from?.n ?? from?.e}</b>
                <small>{decodeRfc2047(r.subject) || '(No subject)'}</small>
              </span>
              <button
                className="sift-tool"
                aria-label={`Leave out ${from?.n ?? from?.e}: ${decodeRfc2047(r.subject)}`}
                onClick={() => toggle(rowKey(r))}
              >
                <X size={15} />
              </button>
            </li>
          );
        })}
      </ul>
      {more > 0 && <p>and {more} more</p>}
    </div>
  );
}
