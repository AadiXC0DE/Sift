import type { Scope } from './engine';

/** Human names for every bindable action; the one list Settings and Help show. */
export interface ActionInfo {
  scope: Scope;
  action: string;
  title: string;
  section: 'Navigate' | 'Conversations' | 'Reading' | 'Go to' | 'App';
}

export const actionCatalog: ActionInfo[] = [
  { scope: 'list', action: 'focusNext', title: 'Next conversation', section: 'Navigate' },
  { scope: 'list', action: 'focusPrev', title: 'Previous conversation', section: 'Navigate' },
  { scope: 'list', action: 'open', title: 'Open conversation', section: 'Navigate' },
  { scope: 'thread', action: 'back', title: 'Back to list', section: 'Navigate' },
  { scope: 'list', action: 'toggleSelect', title: 'Select conversation', section: 'Navigate' },
  { scope: 'list', action: 'extendDown', title: 'Extend selection down', section: 'Navigate' },
  { scope: 'list', action: 'extendUp', title: 'Extend selection up', section: 'Navigate' },
  { scope: 'list', action: 'selectAll', title: 'Select all', section: 'Navigate' },
  { scope: 'global', action: 'search', title: 'Search', section: 'Navigate' },

  { scope: 'list', action: 'archive', title: 'Archive', section: 'Conversations' },
  { scope: 'list', action: 'done', title: 'Mark as done', section: 'Conversations' },
  { scope: 'list', action: 'trash', title: 'Move to Trash', section: 'Conversations' },
  { scope: 'list', action: 'spam', title: 'Mark as spam', section: 'Conversations' },
  { scope: 'list', action: 'star', title: 'Star or unstar', section: 'Conversations' },
  { scope: 'list', action: 'markRead', title: 'Mark as read', section: 'Conversations' },
  { scope: 'list', action: 'markUnread', title: 'Mark as unread', section: 'Conversations' },
  { scope: 'list', action: 'snooze', title: 'Snooze', section: 'Conversations' },
  { scope: 'list', action: 'mute', title: 'Mute or unmute', section: 'Conversations' },
  { scope: 'list', action: 'label', title: 'Label', section: 'Conversations' },
  { scope: 'list', action: 'move', title: 'Move to a label', section: 'Conversations' },
  { scope: 'global', action: 'undo', title: 'Undo', section: 'Conversations' },
  { scope: 'global', action: 'copyCode', title: 'Copy the newest code', section: 'Conversations' },

  { scope: 'thread', action: 'reply', title: 'Reply', section: 'Reading' },
  { scope: 'thread', action: 'draftReply', title: 'Suggest a reply', section: 'Reading' },
  { scope: 'thread', action: 'useReply1', title: 'Use the first suggested reply', section: 'Reading' },
  { scope: 'thread', action: 'useReply2', title: 'Use the second suggested reply', section: 'Reading' },
  { scope: 'thread', action: 'useReply3', title: 'Use the third suggested reply', section: 'Reading' },
  { scope: 'thread', action: 'replyAll', title: 'Reply all', section: 'Reading' },
  { scope: 'thread', action: 'forward', title: 'Forward', section: 'Reading' },
  { scope: 'thread', action: 'nextMsg', title: 'Next message', section: 'Reading' },
  { scope: 'thread', action: 'prevMsg', title: 'Previous message', section: 'Reading' },
  { scope: 'thread', action: 'toggleMsg', title: 'Expand or collapse message', section: 'Reading' },
  { scope: 'thread', action: 'archiveNext', title: 'Archive and go to next', section: 'Reading' },
  { scope: 'thread', action: 'archivePrev', title: 'Archive and go to previous', section: 'Reading' },
  { scope: 'thread', action: 'find', title: 'Find in conversation', section: 'Reading' },
  { scope: 'thread', action: 'summarize', title: 'Summarize conversation', section: 'Reading' },
  { scope: 'thread', action: 'person', title: 'About the sender', section: 'Reading' },

  { scope: 'global', action: 'goInbox', title: 'Inbox', section: 'Go to' },
  { scope: 'global', action: 'nextTab', title: 'Next inbox tab', section: 'Go to' },
  { scope: 'global', action: 'prevTab', title: 'Previous inbox tab', section: 'Go to' },
  { scope: 'global', action: 'goStarred', title: 'Starred', section: 'Go to' },
  { scope: 'global', action: 'goSnoozed', title: 'Snoozed', section: 'Go to' },
  { scope: 'global', action: 'goSent', title: 'Sent', section: 'Go to' },
  { scope: 'global', action: 'goDrafts', title: 'Drafts', section: 'Go to' },
  { scope: 'global', action: 'goArchive', title: 'Archive', section: 'Go to' },
  { scope: 'global', action: 'goAllMail', title: 'All Mail', section: 'Go to' },
  { scope: 'global', action: 'catchUp', title: 'Catch up', section: 'Go to' },
  { scope: 'global', action: 'cleanUp', title: 'Clean up', section: 'Go to' },
  { scope: 'global', action: 'goCalendar', title: 'Calendar', section: 'Go to' },
  { scope: 'global', action: 'goFiles', title: 'Files', section: 'Go to' },
  { scope: 'global', action: 'accountAll', title: 'All accounts', section: 'Go to' },
  ...Array.from({ length: 9 }, (_, i) => ({
    scope: 'global' as const,
    action: `account${i + 1}`,
    title: `Account ${i + 1}`,
    section: 'Go to' as const,
  })),

  { scope: 'global', action: 'compose', title: 'Compose', section: 'App' },
  { scope: 'global', action: 'palette', title: 'Command palette', section: 'App' },
  { scope: 'global', action: 'ask', title: 'Ask about your mail', section: 'App' },
  { scope: 'global', action: 'syncNow', title: 'Sync now', section: 'App' },
  { scope: 'global', action: 'settings', title: 'Settings', section: 'App' },
  { scope: 'global', action: 'toggleSidebar', title: 'Show or hide sidebar', section: 'App' },
  { scope: 'global', action: 'cyclePane', title: 'Change reading pane', section: 'App' },
  { scope: 'global', action: 'larger', title: 'Larger', section: 'App' },
  { scope: 'global', action: 'smaller', title: 'Smaller', section: 'App' },
  { scope: 'global', action: 'help', title: 'Keyboard shortcuts', section: 'App' },
];

export const actionId = (a: { scope: Scope; action: string }): string => `${a.scope}:${a.action}`;

/**
 * Actions that exist in both the list and the reader follow the list's binding,
 * so remapping "Archive" once changes it in both places.
 */
export const mirroredInThread = new Set([
  'archive',
  'done',
  'trash',
  'spam',
  'star',
  'markRead',
  'markUnread',
  'snooze',
  'mute',
  'label',
  'move',
]);
