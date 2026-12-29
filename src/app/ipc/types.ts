// DTO mirror of src-tauri/src/dto.rs - check-dto-sync.ts enforces field parity.
import type { ReplyIdea } from '../../features/ai/ipc';
import type { OwnAddress } from '../../features/addresses/ipc';

import type { Card } from '../../features/at-hand/ipc';
import type { StepKind } from '../../features/actions/steps';
import type { LogEntry } from '../../features/rules/ipc';
import type { Theme } from '../../features/themes/theme';

export interface Account {
  id: string;
  provider: string;
  email: string;
  display_name?: string | null;
  avatar_url?: string | null;
  color: string;
  auth_kind: string;
  history_id?: string | null;
  sync_state: string;
  last_sync_at?: number | null;
  created_at: number;
  sort_order: number;
  signature_html?: string | null;
  /** Rust `granted_scope`: what Google actually granted; gates permanent deletion. */
  grantedScope?: string | null;
  /** The others it writes from. */
  addresses?: OwnAddress[];
}

/**
 * Attachment DTOs that are Rust-internal (never serialized across the IPC
 * boundary) keep their Rust field names here so the DTO-sync gate can see the
 * contract explicitly: `part_id`, `gmail_att_id`, `content_id`, `is_inline`,
 * `data_error`, `local_path`, `cache_state`, `decoded_size` on
 * `dto::AttachmentRecord`, and the `CacheState` values it carries.
 */
export interface AttachmentRecordFields {
  part_id: string;
  gmail_att_id?: string | null;
  content_id?: string | null;
  is_inline: boolean;
  data_error?: string | null;
  local_path?: string | null;
  cache_state: 'missing' | 'metadata' | 'ready' | 'unverified';
  decoded_size?: number | null;
}
export interface SyncStatus {
  account_id: string;
  phase: string;
  done: number;
  total: number;
  /**
   * Whether `total` is a real message count (P4.6). `false`/absent means the
   * mailbox is still being listed: show indeterminate progress, never
   * "mailbox empty". The backend always sends it; it is optional here so
   * test fixtures that predate it read as "unknown" instead of lying.
   */
  totalKnown?: boolean;
  last_error?: string | null;
}

/**
 * Native connectivity for one account (P4.6). The host reachability hint is
 * only a hint; `state` is backed by the outcome of real provider operations.
 */
export interface ConnectivityState {
  accountId: string;
  state: 'online' | 'offline' | 'degraded' | 'reauth_required';
  /** Unix ms of the last successful provider operation, if any. */
  lastOkAt?: number | null;
  lastError?: string | null;
  /** Unix ms when the account entered this state. */
  since: number;
}
export interface Label {
  account_id: string;
  id: string;
  name: string;
  kind: string;
  color_bg?: string | null;
  color_fg?: string | null;
  visible: boolean;
  unread_count: number;
  total_count: number;
  sort_order: number;
  /** The leaf of a hierarchical name (`a/b` -> `b`), for display (P8.5). */
  displayName?: string;
  /** The parent label's id, resolved from this account's own label set. */
  parentId?: string;
  /** Nesting depth of the display name: 0 for a top-level label. */
  depth: number;
}
export type View =
  | { kind: 'inbox' }
  | { kind: 'starred' }
  | { kind: 'snoozed' }
  | { kind: 'sent' }
  | { kind: 'drafts' }
  | { kind: 'archive' }
  /**
   * All Mail (P3.6): every thread with at least one message outside
   * Trash/Junk. A MAILBOX scope, not an account scope — it never maps onto
   * the unified "all accounts" selection; `accountIds` still filters rows.
   */
  | { kind: 'all_mail' }
  | { kind: 'spam' }
  | { kind: 'trash' }
  | { kind: 'label'; labelId: string }
  | { kind: 'search'; q: string };
/**
 * Account-qualified thread identity (P3.2). Provider thread IDs are only
 * unique within an account, so every navigation/action target carries the pair.
 */
export type ThreadRef = { accountId: string; threadId: string };
/**
 * Account-qualified message identity (P4.2). Provider message IDs are only
 * unique within an account, so every read/mutation target carries the pair.
 */
export type MessageRef = { accountId: string; messageId: string };
/** Account-qualified attachment identity (P4.2). */
export type AttachmentRefKey = { accountId: string; attachmentId: string };
/** Result of `attachments_save_as`; a cancelled dialog is a normal outcome. */
export interface SaveAsResult {
  path?: string | null;
  cancelled: boolean;
}
/** Result of a message-level Save All. */
export interface SaveAllResult {
  saved: number;
  failed: AttachmentRefKey[];
}
export interface ThreadsQuery {
  accountIds: string[];
  view: View;
  cursor?: string;
  limit: number;
  unread_only?: boolean;
  has_attachment?: boolean;
  /** One part of the split inbox; absent shows every conversation. */
  split?: InboxSplit | null;
}
export type InboxSplit = 'people' | 'notifications' | 'newsletters' | 'waiting';
/** Unread inbox conversations in each split, and in each of the user's tabs by id. */
export type SplitCounts = Record<InboxSplit, number> & { tabs: Record<string, number> };
/** One of the user's own inbox tabs: a name with a search or a description. Mirrors `tabs.rs`. */
export interface InboxTab {
  id: string;
  name: string;
  query: string;
  /** Instead of a search: what belongs in it, for the user's AI to decide. */
  words?: string;
  /** New mail in it comes without a notification. */
  quiet?: boolean;
}
/** Reusable text the composer inserts with `;name`. */
export interface Snippet {
  name: string;
  body: string;
  /** For a new message that has none yet. */
  subject?: string;
}
export interface Address {
  n?: string;
  e: string;
  me?: boolean;
}
export interface ThreadRow {
  accountId: string;
  id: string;
  subject: string;
  snippet: string;
  participants: Address[];
  lastMessageAt: number;
  messageCount: number;
  unreadCount: number;
  isStarred: boolean;
  hasAttachments: boolean;
  labelIds: string[];
  snoozedUntil?: number;
  /** P8.2: an open reminder on this thread, for the subtle row indicator. */
  reminderAt?: number | null;
  /** Search only: the attached file with the words, when the mail does not say them. */
  matchedFile?: string;
  /** What is new, in one line, when that was prepared. Shown for the snippet. */
  line?: string;
  /** Who is waited for, when that is known. */
  waiting?: 'you' | 'them';
  /** New messages in it skip the inbox. */
  muted?: boolean;
  serverOnly?: boolean;
  /** The organization whose logo it may carry. See features/faces. */
  face?: string;
}
export interface ThreadsPage {
  rows: ThreadRow[];
  nextCursor?: string;
  total?: number;
  generation: number;
}

/**
 * One recoverable problem with a query (P7.1). `kind` is stable: an invalid
 * date or over-nested group makes the query unmatchable, an unknown operator
 * is preserved as literal text and reported here so the UI can offer
 * "Search Gmail for full syntax".
 */
export interface QueryHint {
  kind: string;
  message: string;
  token?: string;
}

/**
 * One page of search results (P7.1/P7.3). A superset of `ThreadsPage`, so a
 * caller that only reads rows keeps working.
 */
export interface SearchPage {
  rows: ThreadRow[];
  nextCursor?: string;
  total?: number;
  generation: number;
  hints: QueryHint[];
  query: string;
  /** Accounts whose server search failed while others succeeded. */
  failedAccounts: string[];
  /** The result is limited to downloaded mail. */
  localOnly: boolean;
}

/**
 * A saved search (P7.4): a validated query plus an account scope. It never
 * holds a copy of any message.
 */
export interface SavedSearch {
  id: string;
  name: string;
  query: string;
  /** An empty scope matches nothing; a scope is never widened to all accounts. */
  accountScope: string[];
  /** Scope entries whose account no longer exists, offered for editing. */
  missingAccounts: string[];
  sortOrder: number;
  createdAt: number;
  /** The AST version the stored query was validated against. */
  astVersion: number;
  /** Lazy count: absent until the mailbox is visible and asks for one. */
  matchCount?: number;
  countedAt?: number;
}

export interface SavedSearchInput {
  id?: string;
  name: string;
  query: string;
  accountScope: string[];
  sortOrder?: number;
}

export interface SavedSearchCount {
  id: string;
  count: number;
  computedAt: number;
}
export interface AttachmentMeta {
  id: string;
  filename?: string | null;
  mime: string;
  size: number;
  isInline: boolean;
  downloaded: boolean;
}
export interface ListUnsub {
  url?: string;
  mailto?: string;
  oneClick: boolean;
  /** Every structured header entry, in header order (P9.4). Optional only so
   * pre-P9.4 fixtures keep typechecking. */
  targets?: UnsubscribeTarget[];
}

/** One parsed `List-Unsubscribe` entry (P9.4). */
export interface UnsubscribeTarget {
  /** `https` | `http` | `mailto` | `other`. */
  scheme: string;
  url: string;
}

/**
 * Outcome of one user-initiated unsubscribe (P9.4). When the fields say Sift
 * will not POST on the user's behalf, `reason`/`detail` explain why and `url`
 * or `mailto` is the labelled fallback.
 */
export interface UnsubscribeResult {
  /** `one_click` | `open_link` | `mailto` | `none`. */
  method: string;
  done: boolean;
  url?: string;
  mailto?: string;
  reason?: string;
  status?: number;
  detail?: string;
  targets: UnsubscribeTarget[];
}
export interface MessageMeta {
  id: string;
  internalDate: number;
  from: Address;
  to: Address[];
  cc: Address[];
  bcc: Address[];
  replyTo?: string;
  subject: string;
  snippet: string;
  isUnread: boolean;
  isStarred: boolean;
  isDraft: boolean;
  isSentByMe: boolean;
  labelIds: string[];
  hasAttachments: boolean;
  attachments: AttachmentMeta[];
  bodyState: 'none' | 'fetched' | 'error';
  listUnsubscribe?: ListUnsub;
  /** The organization whose logo it may carry. */
  face?: string;
  /** Which of several own addresses an answer goes out from. */
  replyFrom?: string;
}
export interface ThreadDetail {
  accountId: string;
  id: string;
  subject: string;
  labelIds: string[];
  messages: MessageMeta[];
  /** New messages in it skip the inbox. */
  muted?: boolean;
  /** Ready before the conversation was opened, if nothing newer has arrived. */
  prepared?: { replies: ReplyIdea[]; waiting: boolean };
  /** The tab in words it is in, and why. */
  inTab?: { tabId: string; name: string; reason: string; byUser: boolean };
  /** Codes, parcels, trips, bookings and bills, each on its message. */
  atHand?: Card[];
  /** What the user's rules did here, each with its reason. */
  rules?: LogEntry[];
  /** Replies a rule had written, under the name of the rule. */
  ruleReplies?: ReplyIdea[];
}
export interface MessageBody {
  messageId: string;
  state: 'ready' | 'loading' | 'error';
  html?: string;
  text?: string;
  remoteImageCount: number;
  trackerCount: number;
  darkSafe: boolean;
  /** What the backend actually did for this read; never a policy request. */
  remoteImagesAllowed: boolean;
  /**
   * The effective policy used: `block` | `ask` | `allow` (P9.1). The backend
   * always sends these four; they are optional here only so fixtures written
   * before the policy existed still typecheck.
   */
  remoteContentMode?: string;
  /** Bumped whenever this account's effective permission changes. */
  privacyGeneration?: number;
  /** Bumped when the sanitizer's output for the same input changes. */
  renderVersion?: number;
  /** Inline references that could not be resolved from cached parts. */
  unresolvedInlineCount?: number;
}

/**
 * The visible remote-content policy and the state the privacy panel needs
 * (P9.1). `choicePending` is true while an upgraded database still has to
 * answer the one-time compact privacy choice.
 */
export interface RemoteContentPolicy {
  mode: string;
  choicePending: boolean;
  allowedSenders: string[];
  generation: number;
  privacyNotice: string;
}
/** Result of `attachments_open` (Rust `display_name`, `cache_basename`,
 * `decoded_size`, `requires_confirmation`). */
export interface AttachmentOpenResult {
  accountId: string;
  attachmentId: string;
  state: string;
  path?: string | null;
  displayName?: string | null;
  cacheBasename: string;
  mime: string;
  size: number;
  decodedSize?: number | null;
  requiresConfirmation: boolean;
}

/** One attachment transfer state record (Rust `request_id`,
 * `transferred_bytes`). */
export interface AttachmentProgress {
  accountId: string;
  attachmentId: string;
  requestId: string;
  state: 'queued' | 'downloading' | 'ready' | 'failed' | 'cancelled';
  transferredBytes: number;
  totalBytes?: number | null;
  errorCode?: string | null;
}

export interface AttachmentRef {
  name: string;
  mime: string;
  size: number;
  /** Empty until it was downloaded. */
  path: string;
  /** Where in Gmail it is from, when it was attached on a phone or on the web. */
  gmail?: { messageId: string; partId: string };
}
export type ActionKind =
  | { kind: 'archive' }
  | { kind: 'unarchive' }
  | { kind: 'trash' }
  | { kind: 'untrash' }
  | { kind: 'spam' }
  | { kind: 'unspam' }
  | { kind: 'deleteForever' }
  | { kind: 'star'; on: boolean }
  | { kind: 'read'; on: boolean }
  | { kind: 'addLabel'; labelId: string }
  | { kind: 'removeLabel'; labelId: string }
  | { kind: 'moveTo'; labelId: string };

export type ThreadAction = {
  accountId: string;
  threadIds: string[];
  action: ActionKind;
};

/** One account-qualified target of a gesture (P6.3). */
export interface GestureTarget {
  accountId: string;
  threadId: string;
}

/** The states of the durable operation machine (P6.1). */
export type OperationState = 'pending' | 'inflight' | 'uncertain' | 'done' | 'failed' | 'cancelled';

/**
 * A lightweight outbox row (P6.6). Raw payloads — which can hold a whole MIME
 * message — are never sent to the list UI; these fields are the durable
 * summary columns written at enqueue.
 */
export interface OutboxOp {
  /** Rust `op_id`. */
  opId: number;
  accountId: string;
  kind: string;
  state: OperationState;
  action: string;
  /** Rust `recipient_summary`. */
  recipientSummary?: string | null;
  subject?: string | null;
  /** Rust `scheduled_at`: when a queued send is due. */
  scheduledAt?: number | null;
  /** Rust `retry_at`: the next attempt or reconciliation. */
  retryAt?: number | null;
  createdAt: number;
  /** Rust `error_code`. */
  errorCode?: string | null;
  errorMessage?: string | null;
  draftId?: string | null;
  revision?: number | null;
  requiresDuplicateAck: boolean;
}

export interface OutboxCounts {
  pending: number;
  inflight: number;
  uncertain: number;
  done: number;
  failed: number;
  cancelled: number;
}

export interface OutboxPage {
  operations: OutboxOp[];
  nextCursor?: string | null;
  total: number;
  counts: OutboxCounts;
}

/** The result of one gesture: its operation ids, per account (Rust
 * `gesture_id`). */
export interface GestureResponse {
  gestureId: string;
  operations: OutboxOp[];
  failures?: { accountId: string; code: string; message: string }[];
}

/**
 * The Rust names behind the camelCase wire fields above, kept explicit for the
 * DTO-sync gate: `op_id`, `error_message`, `draft_id`,
 * `requires_duplicate_ack` on `dto::OutboxOpSummary`; `next_cursor` on
 * `dto::OutboxPage`; `gesture_id`, `targets` on `dto::ThreadsActionRequest`
 * and `dto::SnoozeClearRequest`; `wake_at`, `wake_unread` on
 * `dto::SnoozeSetRequest`.
 */
export type DraftState = 'editing' | 'queued' | 'sent' | 'failed';
export interface Draft {
  localId: string;
  accountId: string;
  fromEmail?: string;
  remoteDraftId?: string;
  remoteMessageId?: string;
  threadId?: string;
  inReplyToMessageId?: string;
  rfcMessageId?: string;
  parentRfcMessageId?: string;
  references?: string[];
  mode: string;
  toJson: Address[];
  ccJson: Address[];
  bccJson: Address[];
  subject: string;
  bodyHtml: string;
  attachmentsJson: AttachmentRef[];
  revision: number;
  savedRevision?: number;
  remoteRevision?: number;
  state: DraftState;
  notBefore?: number;
  scheduledAt?: number;
  scheduledTimezone?: string;
  scheduledLocalTime?: string;
  updatedAt?: number;
}
/** A message the user has sent that Gmail doesn't list yet. */
export interface OnTheWay {
  accountId: string;
  localId: string;
  fromEmail?: string | null;
  opId: number;
  /** `waiting` can be undone, `sending` can't, `sent` is with Gmail. */
  state: 'waiting' | 'sending' | 'sent';
  at: number;
  /** The conversation it answers. */
  threadId?: string | null;
  /** Where Gmail's copy is, once it is here. */
  arrivedIn?: string | null;
  to: Address[];
  cc: Address[];
  subject: string;
  snippet: string;
  bodyHtml: string;
  files: string[];
}
export interface DraftPage {
  drafts: Draft[];
  nextCursor?: string;
}
export interface SendHandle {
  opId: number;
  notBefore: number;
  /** P8.1: the UTC deadline the user chose; absent for an immediate send. */
  scheduledAt?: number;
  /** The exact local wall time the user picked (`YYYY-MM-DDTHH:MM`). */
  scheduledLocalTime?: string;
  /** The IANA zone that wall time belongs to. */
  scheduledTimezone?: string;
}
/** A time the user chose for Send Later. The backend checks that both agree. */
export interface ScheduleRequest {
  kind: 'custom';
  notBefore: number;
  /** `YYYY-MM-DDTHH:MM`, exactly as picked. */
  localTime: string;
  /** The IANA zone of that wall time. */
  timezone: string;
}
export interface ComposeLimits {
  rawMimeLimitBytes: number;
}
export interface RemoteDraft {
  remoteDraftId: string;
  messageId?: string;
  threadId?: string;
  rfcMessageId?: string;
}
export interface Contact {
  email: string;
  name?: string | null;
  lastUsedAt: number;
  useCount: number;
}
export interface OwnStep {
  what: StepKind;
  /** For labels: the name. */
  label: string;
  /** For snooze: “tomorrow”, worked out each time. */
  when: string;
}
export interface OwnAction {
  id: string;
  name: string;
  steps: OwnStep[];
}
export interface Settings {
  theme: string;
  /** One of Sift's accents, or `theme` for the one the colour theme brings. */
  accent: string;
  /** The colour theme in use; `null` is Sift's own. */
  colorTheme: Theme | null;
  /** The ones the user made or pasted. */
  customThemes: Theme[];
  /** Several steps under one name; see features/own-actions. */
  customActions: OwnAction[];
  uiFont: string;
  density: string;
  readingPane: string;
  avatarsInList: boolean;
  /** Logos of organizations, each fetched from its own site. */
  showLogos: boolean;
  snippetLines: number;
  /** Headings for days in lists that are sorted by time. */
  groupByDay: boolean;
  /** The colors the user gave to labels; see lib/labelColor. */
  labelColors: Record<string, string>;
  sidebarLabels: string;
  messageFont: string;
  messageFontSize: number;
  /** Percent of the normal size, for the whole window. */
  interfaceScale: number;
  darkModeEmails: string;
  afterArchive: string;
  undoSendDelay: number;
  undoToastDuration: number;
  markAsRead: string;
  replyDefault: string;
  sendAndArchiveDefault: boolean;
  wakeSnoozedUnread: boolean;
  splitInbox: boolean;
  /** One notification a day: `off`, `weekdays` or `daily`. */
  brief: string;
  /** When it comes, `HH:MM`. */
  briefAt: string;
  /** Closing the window leaves Sift running. Changed with `background_set`. */
  keepRunning: boolean;
  notifications: string;
  /** P8.4: hide the subject line in the notification body. */
  notificationsHideSubject: boolean;
  /** Nothing is announced before this moment. 0 is never. */
  notificationsPausedUntil: number;
  /** P8.4: accounts the user turned notifications off for. */
  notificationsMutedAccounts: string[];
  sound: string;
  dockBadge: string;
  remoteImages: string;
  /** `allow` (the default) | `ask` | `block`. */
  remoteContentMode: string;
  /** True while the one-time upgrade privacy choice is unanswered. */
  remoteContentChoicePending: boolean;
  stripTrackers: boolean;
  offlineBodyCache: string;
  attachmentCacheSize: string;
  pollFocused: number;
  pollBackground: number;
  /** P11.1: run one network-only check per launch. Never downloads or installs. */
  updatesAutoCheck: boolean;
  /** P11.1: unix ms of the last completed check; 0 means never. */
  updatesLastCheckAt: number;
  /** P11.1: `''` (never) | `up-to-date` | `no-release` | `available` | `failed`. */
  updatesLastCheckState: string;
  /** P11.1: the version the last check found, empty when it found none. */
  updatesLastCheckVersion: string;
  /** P11.1: why the last check failed, empty when it did not. */
  updatesLastCheckError: string;
  /** Codes, parcels, trips, bookings and bills are looked for in mail. */
  atHand: boolean;
}
export const defaultSettings: Settings = {
  theme: 'system',
  accent: 'blue',
  colorTheme: null,
  customThemes: [],
  customActions: [],
  uiFont: 'system',
  density: 'default',
  readingPane: 'right',
  avatarsInList: true,
  showLogos: true,
  snippetLines: 1,
  groupByDay: true,
  labelColors: {},
  sidebarLabels: 'collapse',
  messageFont: 'system',
  messageFontSize: 14,
  interfaceScale: 100,
  darkModeEmails: 'auto',
  afterArchive: 'next',
  undoSendDelay: 10,
  undoToastDuration: 8,
  markAsRead: 'on-open',
  replyDefault: 'reply',
  sendAndArchiveDefault: true,
  wakeSnoozedUnread: true,
  splitInbox: false,
  brief: 'off',
  briefAt: '08:00',
  keepRunning: true,
  notifications: 'inbox',
  notificationsHideSubject: false,
  notificationsPausedUntil: 0,
  notificationsMutedAccounts: [],
  sound: 'subtle',
  dockBadge: 'unread',
  remoteImages: 'always',
  remoteContentMode: 'allow',
  remoteContentChoicePending: false,
  stripTrackers: true,
  offlineBodyCache: '2y',
  attachmentCacheSize: '512MB',
  pollFocused: 15,
  pollBackground: 60,
  updatesAutoCheck: true,
  updatesLastCheckAt: 0,
  updatesLastCheckState: '',
  updatesLastCheckVersion: '',
  updatesLastCheckError: '',
  atHand: true,
};

/** What Sift does without its window. */
export interface BackgroundState {
  keepRunning: boolean;
  /** Start with the computer, in the background. */
  startAtLogin: boolean;
}

/** Counts the removal dialog shows before an account is deleted (P4.4). */
export interface RemovalCounts {
  drafts: number;
  queued: number;
  uncertainSends: number;
}

/** One class of app-owned cache; `items` counts rows or files, whichever applies. */
export interface StorageCategory {
  bytes: number;
  items: number;
}

/**
 * Settings -> Storage payload (P10.4). Sizes are exact app-owned bytes, not
 * filesystem allocation, so a clear action can be verified against them.
 */
export interface StorageUsage {
  metadata: StorageCategory;
  bodies: StorageCategory;
  attachments: StorageCategory;
  draftCache: StorageCategory;
  /** Configured cap for `attachments`, in bytes (eviction target, not usage). */
  attachmentCacheLimitBytes: number;
  /**
   * P10.4: bytes held by pinned (offline) attachments, which eviction never
   * touches. Reported separately so the panel can explain why usage can exceed
   * the cap without anything being wrong.
   */
  pinnedBytes: number;
  /** Backend-reported sum of the four categories. */
  totalBytes: number;
  /** Unix ms when the backend measured. */
  computedAt: number;
}

/**
 * One local rule (P8.3). The vocabulary is closed: conditions are
 * sender/recipient/subject/hasAttachment, actions are add label, archive, mark
 * read, star and move to Junk.
 */
export interface RuleCondition {
  field: string;
  op: string;
  value: string;
}
export interface RuleAction {
  kind: string;
  labelId?: string;
}
export interface MailRule {
  id: string;
  accountId: string;
  name: string;
  enabled: boolean;
  /** Rust `match_mode`: `all` or `any`. */
  match: string;
  conditions: RuleCondition[];
  actions: RuleAction[];
  sortOrder: number;
  revision: number;
  /** Set when the rule disabled itself because an action failed. */
  lastError?: string | null;
}
/** One row of an "Apply to existing mail" preview: nothing has happened yet. */
export interface RulePreviewRow {
  messageId: string;
  threadId: string;
  subject: string;
  fromName?: string | null;
  fromEmail: string;
  wouldJunk: boolean;
}
export interface RulePreview {
  count: number;
  sample: RulePreviewRow[];
}

/** One choice the composer offers for a delayed send (P8.1). */
export interface SendLaterOption {
  /** `now` | `tomorrow` | `custom`. */
  id: string;
  label: string;
  /** Rust `not_before`: present for the fixed choices, absent for "choose". */
  notBefore?: number;
}

/**
 * What the settings surface needs to describe notification behaviour
 * truthfully (P8.4), including whether the OS granted permission.
 */
export interface NotificationState {
  enabled: boolean;
  /** `granted` | `denied` | `prompt` | `unsupported`. */
  permission: string;
  /** `off` | `inbox` | `vip`. */
  filter: string;
  hideSubject: boolean;
  /** `none` | `native`; there is no in-app sound path any more. */
  sound: string;
  /** Accounts the user turned notifications off for. */
  mutedAccounts: string[];
}

export type SetupProgress =
  'connecting' | 'authenticating' | 'listing' | 'syncing' | 'done' | { error: string };
