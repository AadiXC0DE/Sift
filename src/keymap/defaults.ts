import { actionCatalog, actionId, mirroredInThread } from './actions';
import type { Binding } from './engine';

/** `scope:action` → keys. The first key is the one shown in menus and tooltips. */
export type Keymap = Record<string, string[]>;

export const siftKeymap: Keymap = {
  'list:focusNext': ['j', '↓'],
  'list:focusPrev': ['k', '↑'],
  'list:open': ['↩', 'o'],
  'thread:back': ['u'],
  'list:toggleSelect': ['x'],
  'list:extendDown': ['⇧j', '⇧↓'],
  'list:extendUp': ['⇧k', '⇧↑'],
  'list:selectAll': ['⌘a'],
  'global:search': ['/'],
  'list:archive': ['e'],
  'list:done': ['d'],
  'list:trash': ['#', '⌫', 'del'],
  'list:spam': ['!'],
  'list:star': ['s'],
  'list:markRead': ['⇧i'],
  'list:markUnread': ['⇧u'],
  'list:snooze': ['h'],
  'list:mute': ['⇧m'],
  'list:label': ['l'],
  'list:move': ['v'],
  'global:undo': ['z', '⌘z'],
  'global:copyCode': ['⇧c'],
  'thread:reply': ['r'],
  'thread:draftReply': ['⇧r'],
  'thread:useReply1': ['1'],
  'thread:useReply2': ['2'],
  'thread:useReply3': ['3'],
  'thread:replyAll': ['a'],
  'thread:forward': ['f'],
  'thread:nextMsg': ['n'],
  'thread:prevMsg': ['p'],
  'thread:toggleMsg': ['o'],
  'thread:archiveNext': [']'],
  'thread:archivePrev': ['['],
  'thread:find': ['⌘f'],
  'thread:summarize': ['m'],
  'thread:person': ['i'],
  'global:goInbox': ['g i'],
  'global:nextTab': ['}'],
  'global:prevTab': ['{'],
  'global:goStarred': ['g s'],
  'global:goSnoozed': ['g h'],
  'global:goSent': ['g t'],
  'global:goDrafts': ['g d'],
  'global:goArchive': ['g a'],
  'global:goAllMail': ['g m'],
  'global:catchUp': ['g c'],
  'global:cleanUp': ['g u'],
  'global:goCalendar': ['g w'],
  'global:goFiles': ['g f'],
  'global:accountAll': ['⌘0'],
  ...Object.fromEntries(Array.from({ length: 9 }, (_, i) => [`global:account${i + 1}`, [`⌘${i + 1}`]])),
  'global:compose': ['c', '⌘n'],
  'global:palette': ['⌘k'],
  'global:ask': ['⌘j'],
  'global:syncNow': ['⌘r'],
  'global:settings': ['⌘,'],
  'global:toggleSidebar': ['⌘\\'],
  'global:cyclePane': ['`'],
  'global:larger': ['⌘=', '⌘+'],
  'global:smaller': ['⌘-'],
  'global:help': ['?'],
};

/** Presets only list what differs from Sift's own map. */
export const presets = {
  sift: {},
  gmail: {
    'list:archive': ['e', 'y'],
    'list:snooze': ['b'],
    'global:goSnoozed': ['g b'],
    'global:goAllMail': ['g a'],
    'global:goArchive': [],
  },
  superhuman: {
    'list:markUnread': ['u', '⇧u'],
    'thread:back': [],
    'global:goArchive': ['g e'],
  },
  // Single keys and Ctrl chords of Outlook on the web and the new Outlook.
  outlook: {
    'list:focusNext': ['↓'],
    'list:focusPrev': ['↑'],
    'list:trash': ['del', '⌫'],
    'list:spam': ['j'],
    'list:star': ['Insert'],
    'list:markRead': ['q'],
    'list:markUnread': ['u'],
    'list:label': ['c'],
    'list:move': ['v', '⌘⇧v'],
    'thread:back': [],
    'thread:reply': ['r', '⌘r'],
    'thread:replyAll': ['⇧r', '⌘⇧r'],
    'thread:draftReply': [],
    'thread:forward': ['⇧f', '⌘⇧f'],
    'thread:nextMsg': [],
    'thread:prevMsg': [],
    'global:goStarred': [],
    'global:goSent': ['g s'],
    'global:compose': ['n', '⌘n'],
    'global:search': ['/', '⌘e'],
    'global:syncNow': ['F9'],
  },
} satisfies Record<string, Keymap>;
export type PresetName = keyof typeof presets;
export const presetNames: { value: PresetName; label: string }[] = [
  { value: 'sift', label: 'Sift' },
  { value: 'gmail', label: 'Gmail' },
  { value: 'superhuman', label: 'Superhuman' },
  { value: 'outlook', label: 'Outlook' },
];

export function resolveKeymap(preset: PresetName, overrides: Keymap): Keymap {
  return { ...siftKeymap, ...presets[preset], ...overrides };
}

/** Expand a keymap into engine bindings, mirroring list actions into the reader. */
export function toBindings(map: Keymap): Binding[] {
  const out: Binding[] = [];
  const readerKeys = new Set<string>();
  for (const info of actionCatalog) {
    if (info.scope === 'thread') for (const key of map[actionId(info)] ?? []) readerKeys.add(key);
  }
  for (const info of actionCatalog) {
    for (const key of map[actionId(info)] ?? []) {
      out.push({ key, scope: info.scope, action: info.action });
      // A key the reader already uses for something else keeps its reader meaning.
      if (info.scope === 'list' && mirroredInThread.has(info.action) && !readerKeys.has(key)) {
        out.push({ key, scope: 'thread', action: info.action });
      }
    }
  }
  for (const [id, keys] of Object.entries(map)) {
    if (!id.startsWith('global:own-')) continue;
    for (const key of keys) out.push({ key, scope: 'global', action: id.slice('global:'.length) });
  }
  return out;
}

export const defaultBindings: Binding[] = toBindings(siftKeymap);
