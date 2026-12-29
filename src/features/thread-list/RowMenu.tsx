import { useEffect, useMemo, useState } from 'react';
import { Menu } from '@base-ui/react/menu';
import {
  Archive,
  AtSign,
  Ban,
  Clock,
  FolderInput,
  Forward,
  Inbox,
  Mail,
  MailOpen,
  Reply,
  ReplyAll,
  Star,
  Tag,
  Trash2,
} from 'lucide-react';
import type { ThreadRow } from '../../app/ipc/types';
import { useKeymapStore } from '../../keymap/keymapStore';
import { useSelection } from '../../stores/selectionStore';
import { useView } from '../../stores/viewStore';
import { Kbd } from '../../ui/Kbd';
import { pushSurface } from '../../ui/overlayStack';
import { copyText } from '../at-hand/store';
import { isMine } from '../people/personStore';
import { useAnswerNext } from '../thread-view/answerNext';
import { listRows, openListPicker, runMailCommand } from './listCommands';
import { rowKey } from './threadWindow';
import '../../styles/row-menu.css';

interface Entry {
  label: string;
  icon: typeof Archive;
  key?: string;
  danger?: boolean;
  run: () => void;
}

/** What a right click on the list offers: for the row, or for everything chosen. */
export function RowMenu({
  at,
  row,
  onClose,
}: {
  at: { x: number; y: number };
  row: ThreadRow;
  onClose: () => void;
}) {
  const [open, setOpen] = useState(true);
  const keymap = useKeymapStore((s) => s.keymap);
  const count = useSelection((s) => s.selectedIds.size);
  const view = useView((s) => s.view.kind);
  // While it is open, keys belong to it.
  useEffect(() => pushSurface({ kind: 'native' }), []);
  const anchor = useMemo(() => ({ getBoundingClientRect: () => new DOMRect(at.x, at.y, 0, 0) }), [at]);

  const many = count > 1;
  const from = row.participants.find((p) => !isMine(p.e)) ?? row.participants[0];
  const answer = (mode: 'reply' | 'reply_all' | 'forward') => () => {
    const ref = { accountId: row.accountId, threadId: row.id };
    useAnswerNext.setState({ next: { ...ref, mode } });
    useView.getState().setOpenThread(ref);
  };
  const groups: Entry[][] = [
    many
      ? []
      : [
          { label: 'Reply', icon: Reply, key: 'thread:reply', run: answer('reply') },
          { label: 'Reply all', icon: ReplyAll, key: 'thread:replyAll', run: answer('reply_all') },
          { label: 'Forward', icon: Forward, key: 'thread:forward', run: answer('forward') },
        ],
    [
      view === 'trash'
        ? { label: 'Move to Inbox', icon: Inbox, run: () => void runMailCommand('untrash', 'list') }
        : {
            label: 'Archive',
            icon: Archive,
            key: 'list:archive',
            run: () => void runMailCommand('archive', 'list'),
          },
      { label: 'Snooze…', icon: Clock, key: 'list:snooze', run: () => void openListPicker('snooze') },
      row.unreadCount > 0
        ? {
            label: 'Mark as read',
            icon: MailOpen,
            key: 'list:markRead',
            run: () => void runMailCommand('markRead', 'list'),
          }
        : {
            label: 'Mark as unread',
            icon: Mail,
            key: 'list:markUnread',
            run: () => void runMailCommand('markUnread', 'list'),
          },
      {
        label: row.isStarred ? 'Remove star' : 'Star',
        icon: Star,
        key: 'list:star',
        run: () => void runMailCommand('star', 'list'),
      },
      { label: 'Label…', icon: Tag, key: 'list:label', run: () => void openListPicker('label') },
      { label: 'Move to…', icon: FolderInput, key: 'list:move', run: () => void openListPicker('move') },
    ],
    many || !from ? [] : [{ label: 'Copy address', icon: AtSign, run: () => void copyText(from.e) }],
    [
      view === 'spam'
        ? { label: 'Not junk', icon: Inbox, run: () => void runMailCommand('notJunk', 'list') }
        : {
            label: 'Mark as spam',
            icon: Ban,
            key: 'list:spam',
            run: () => void runMailCommand('spam', 'list'),
          },
      ...(view === 'trash'
        ? []
        : [
            {
              label: 'Trash',
              icon: Trash2,
              key: 'list:trash',
              danger: true,
              run: () => void runMailCommand('trash', 'list'),
            },
          ]),
    ],
  ].filter((g) => g.length > 0);

  return (
    <Menu.Root
      open={open}
      onOpenChange={(next: boolean) => setOpen(next)}
      onOpenChangeComplete={(next: boolean) => !next && onClose()}
      modal={false}
    >
      <Menu.Portal>
        <Menu.Positioner anchor={anchor} side="bottom" align="start" sideOffset={2} style={{ zIndex: 60 }}>
          <Menu.Popup
            className="sift-row-menu"
            aria-label={
              many ? `${count} conversations` : `Conversation with ${from?.n ?? from?.e ?? 'nobody'}`
            }
          >
            {many && <p>{count} conversations</p>}
            {groups.map((group, i) => (
              <Menu.Group key={i}>
                {group.map(({ label, icon: Icon, key, danger, run }) => (
                  <Menu.Item key={label} onClick={run} data-danger={danger || undefined}>
                    <Icon size={15} strokeWidth={1.7} />
                    <span>{label}</span>
                    {key && keymap[key]?.[0] && <Kbd>{keymap[key][0]}</Kbd>}
                  </Menu.Item>
                ))}
              </Menu.Group>
            ))}
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

/** Which row a click is on, and what a menu for it works on. */
export function aimAt(target: EventTarget | null): ThreadRow | null {
  const key = (target as HTMLElement | null)?.closest?.('[data-row-key]')?.getAttribute('data-row-key');
  const row = key && listRows().find((r) => rowKey(r) === key);
  if (!row) return null;
  const { selectedIds, clearSelection, setFocus } = useSelection.getState();
  // Outside of what is chosen, the click is about this row alone.
  if (!selectedIds.has(key)) clearSelection();
  setFocus(key);
  return row;
}
