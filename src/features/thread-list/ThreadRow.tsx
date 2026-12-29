import React, { memo } from 'react';
import type { ThreadRow as Row } from '../../app/ipc/types';
import { Avatar } from '../../ui/Avatar';
import { formatRowDate } from '../../lib/dates';
import { participantsLabel, recipientsLabel } from '../../lib/names';
import { formatWhen } from '../snooze/when';
import { accentHex } from '../../lib/colors';
import { useAccounts } from '../../stores/accountsStore';
import { useSettings } from '../../stores/settingsStore';
import { decodeRfc2047 } from '../../lib/rfc2047';
import { ownAddresses } from '../addresses/senders';
import { isMine } from '../people/personStore';
import { rowHeightForDensity } from './rowHeight';
import { rowKey } from './threadWindow';
import { LabelChip } from './LabelChip';
import { RowCodeRoom } from '../at-hand/RowCode';
import { withShortcut } from '../../keymap/format';
import { useKeymapStore } from '../../keymap/keymapStore';
import { Archive, BellOff, Clock, Mail, MailOpen, Star, Paperclip, Trash2 } from 'lucide-react';

export type RowAction = 'archive' | 'trash' | 'read' | 'star' | 'snooze' | 'unsnooze';

/**
 * DOM id for a row (P9.5). Provider thread ids are only unique per account, so
 * the id the listbox points at with `aria-activedescendant` has to carry both.
 */
export function rowDomId(row: Pick<Row, 'accountId' | 'id'>): string {
  return `listrow-${row.accountId}-${row.id}`;
}

interface Props {
  row: Row;
  focused: boolean;
  selected: boolean;
  /** The pointer is over this row (tracked by the list, so the row actions can
   * be rendered outside the listbox; see RowActions). */
  hovered: boolean;
  accountColor?: string;
  accountLabel?: string;
  showStripe: boolean;
  /** Position in the listbox and the size of the list, when known (P9.5). */
  posInSet?: number;
  setSize?: number;
  /** Say when it comes back to the inbox, not when its last message came. */
  wakes?: boolean;
  /** Headings say which day it was. */
  underDay?: boolean;
  /** A code it brought that still works. The list draws the button for it. */
  code?: string;
  /** Marks the words that were searched for. */
  mark?: ((text: string) => React.ReactNode) | null;
  onFocus: () => void;
  onToggleSelect: (e: React.MouseEvent) => void;
  onOpen: () => void;
}

const HIDDEN_LABELS = new Set(['INBOX', 'UNREAD', 'STARRED', 'SENT', 'DRAFT', 'SPAM', 'TRASH', 'IMPORTANT']);

/**
 * The row's pointer actions (archive/trash/read/snooze).
 *
 * They are rendered by the *list*, not by the row, for one reason (P9.5): a
 * focusable control inside a listbox option trips `nested-interactive`, and a
 * focusable control beside the option but inside the listbox trips
 * `aria-required-children`. Both are axe serious/critical. The list therefore
 * draws them as an overlay layer that is a sibling of the listbox, aligned with
 * the hovered or keyboard-active row.
 */
export function RowActions({
  row,
  onAction,
  surface,
  focused,
}: {
  row: Row;
  onAction: (kind: RowAction) => void;
  surface: string;
  focused: boolean;
}) {
  const keymap = useKeymapStore((s) => s.keymap);
  const unread = row.unreadCount > 0;
  const actions: { kind: RowAction; label: string; key?: string; icon: React.ReactNode }[] = [
    { kind: 'archive', label: 'Archive', key: keymap['list:archive']?.[0], icon: <Archive size={15} /> },
    { kind: 'trash', label: 'Trash', key: keymap['list:trash']?.[0], icon: <Trash2 size={15} /> },
    {
      kind: 'read',
      label: unread ? 'Mark read' : 'Mark unread',
      key: keymap[unread ? 'list:markRead' : 'list:markUnread']?.[0],
      icon: unread ? <MailOpen size={15} /> : <Mail size={15} />,
    },
    row.snoozedUntil
      ? { kind: 'unsnooze', label: 'Move back to Inbox now', icon: <BellOff size={15} /> }
      : { kind: 'snooze', label: 'Snooze', key: keymap['list:snooze']?.[0], icon: <Clock size={15} /> },
  ];
  return (
    <span className="sift-row-actions" style={{ '--surface': surface } as React.CSSProperties}>
      {actions.map((a) => (
        <button
          key={a.kind}
          type="button"
          aria-label={a.label}
          title={withShortcut(a.label, a.key)}
          // The list is one tab stop; Tab from it reaches the active row's
          // actions rather than buttons on every rendered row (P9.5).
          tabIndex={focused ? 0 : -1}
          onClick={(e) => {
            e.stopPropagation();
            onAction(a.kind);
          }}
        >
          {a.icon}
        </button>
      ))}
    </span>
  );
}

export function rowSurface(focused: boolean, selected: boolean, hover: boolean): string {
  if (focused) return 'var(--bg-row-focus)';
  if (selected) return 'var(--bg-row-selected)';
  if (hover) return 'var(--bg-row-hover)';
  return 'transparent';
}

export const ThreadRowView = memo(function ThreadRowView({
  row,
  focused,
  selected,
  accountColor,
  accountLabel,
  showStripe,
  hovered,
  posInSet,
  setSize,
  wakes,
  underDay,
  code,
  mark,
  onFocus,
  onToggleSelect,
  onOpen,
}: Props) {
  const avatars = useSettings((s) => s.settings.avatarsInList);
  const density = useSettings((s) => s.settings.density);
  const lines = useSettings((s) => s.settings.snippetLines);
  const compact = density === 'compact';
  const ownLine = lines > 1 && !compact;
  const unread = row.unreadCount > 0;
  const labels = row.labelIds.filter((l) => !HIDDEN_LABELS.has(l));
  // A result that was found in a file needs the room for the file's name.
  const noChips = compact || !!row.matchedFile;
  const chips = noChips ? [] : labels.slice(0, 2);
  const overflow = noChips ? 0 : labels.length - chips.length;
  // A conversation the reader sent is headed by its recipients, not by the
  // account that sent it (P3.6).
  const sent = row.waiting === 'them' || (row.labelIds.includes('SENT') && !row.labelIds.includes('INBOX'));
  const own = () => [accountLabel ?? '', ...ownAddresses(useAccounts.getState().accounts)];
  const recipients = sent && accountLabel ? recipientsLabel(row.participants, own()) : null;
  const headline = recipients ?? participantsLabel(row.participants, 1);
  // The other side: a picture of the reader says nothing about the conversation.
  const pictured = row.participants.find((p) => !isMine(p.e)) ?? row.participants[0];
  const people = (
    <span className="sift-row-from" title={`${headline}: ${decodeRfc2047(row.subject)}`}>
      {headline}
      {row.messageCount > 1 && <span className="num"> {row.messageCount}</span>}
    </span>
  );
  const subject = decodeRfc2047(row.subject) || '(No subject)';
  const preview = row.matchedFile || lines === 0 ? '' : decodeRfc2047(row.snippet);
  const marked = (text: string) => (mark ? mark(text) : text);
  const beside = ownLine ? '' : preview;
  const text =
    row.line && !row.matchedFile && !ownLine ? (
      <span className="sift-row-text" data-prepared title={row.line}>
        <b>{marked(subject)}</b> <span>{marked(row.line)}</span>
      </span>
    ) : (
      <span className="sift-row-text">
        <b>{marked(subject)}</b> {marked(beside)}
      </span>
    );
  const wake = wakes && row.snoozedUntil ? formatWhen(row.snoozedUntil).replace(',', '') : null;
  const date = wake ? (
    <span className="sift-row-wake num">
      <Clock size={12} aria-hidden />
      <span className="sr-only">Comes back </span>
      {wake[0].toUpperCase() + wake.slice(1)}
    </span>
  ) : (
    <span className="sift-row-date num">{formatRowDate(row.lastMessageAt, undefined, underDay)}</span>
  );
  const flags = (
    <>
      {row.muted && (
        <>
          <BellOff data-testid="muted-mark" size={13} color="var(--fg-3)" aria-hidden />
          <span className="sr-only">Muted</span>
        </>
      )}
      {row.isStarred && (
        <Star data-testid="star-affordance" size={14} fill="var(--star)" color="var(--star)" />
      )}
      {row.matchedFile ? (
        <span className="sift-row-file" title={`Found in ${row.matchedFile}`}>
          <Paperclip size={14} aria-hidden />
          <span className="sr-only">Found in </span>
          <span>{row.matchedFile}</span>
        </span>
      ) : (
        row.hasAttachments && <Paperclip data-testid="attachment-affordance" size={14} />
      )}
    </>
  );

  return (
    <div
      role="option"
      id={rowDomId(row)}
      aria-selected={selected}
      aria-posinset={posInSet}
      aria-setsize={setSize}
      className="sift-row"
      data-unread={unread || undefined}
      data-density={density}
      data-row-key={rowKey(row)}
      data-testid={`row-${row.id}`}
      style={{
        height: rowHeightForDensity(density, lines),
        background: rowSurface(focused, selected, hovered),
      }}
      title={showStripe && accountLabel ? accountLabel : undefined}
      onClick={(e) => {
        // Modifier clicks keep the current anchor: resolve the toggle before
        // the focus moves to the clicked row.
        if (e.metaKey || e.ctrlKey || e.shiftKey) {
          onToggleSelect(e);
          onFocus();
          return;
        }
        onFocus();
        onOpen();
      }}
    >
      {showStripe && accountLabel ? <span className="sr-only">Account: {accountLabel}</span> : null}
      {row.waiting === 'them' && <span className="sr-only">No answer yet: </span>}
      {/* The one mark on a row: unread, in the colour of its account. */}
      <span
        aria-hidden
        data-testid="unread-indicator"
        className="sift-row-dot"
        style={unread && showStripe ? { background: accentHex(accountColor ?? 'blue') } : undefined}
      />
      {avatars && !compact && (
        <Avatar email={pictured?.e ?? '?'} name={pictured?.n} size={30} face={row.face} />
      )}
      {compact ? (
        <>
          {people}
          {code && <RowCodeRoom code={code} />}
          {text}
          {flags}
          {date}
        </>
      ) : (
        <div className="sift-row-body">
          <div>
            {people}
            {date}
          </div>
          <div>
            {text}
            {/* By their names in the row's own account (P3.6). */}
            {chips.map((c) => (
              <LabelChip key={c} accountId={row.accountId} id={c} leaf />
            ))}
            {overflow > 0 && <span className="sift-row-date">+{overflow}</span>}
            {flags}
            {code && <RowCodeRoom code={code} />}
          </div>
          {ownLine && (
            <div>
              {/* What it is about, when that is known, and its first words when not. */}
              <span className="sift-row-text" title={row.line ?? undefined}>
                {marked(row.line || preview)}
              </span>
            </div>
          )}
        </div>
      )}
    </div>
  );
});
