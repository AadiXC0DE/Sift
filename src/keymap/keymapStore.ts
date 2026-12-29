import { create } from 'zustand';
import { call } from '../app/ipc/commands';
import { actionCatalog, actionId } from './actions';
import { presets, resolveKeymap, siftKeymap, toBindings, type Keymap, type PresetName } from './defaults';
import { engine } from './engine';

/** What is persisted: the preset and only the actions the user changed. */
interface StoredKeymap {
  version: 2;
  preset: PresetName;
  overrides: Keymap;
}

interface State {
  preset: PresetName;
  overrides: Keymap;
  keymap: Keymap;
  load: () => Promise<void>;
  setPreset: (preset: PresetName) => Promise<void>;
  /** Back to exactly what was there before a preset was chosen. */
  restore: (before: { preset: PresetName; overrides: Keymap }) => Promise<void>;
  /** Give `id` exactly these keys, taking them away from any clashing action. */
  bind: (id: string, keys: string[]) => Promise<void>;
  reset: (id?: string) => Promise<void>;
}

const knownIds = new Set(actionCatalog.map(actionId));

/** Stored data is untrusted input: anything unexpected falls back to defaults. */
export function parseStoredKeymap(raw: unknown): StoredKeymap {
  const fallback: StoredKeymap = { version: 2, preset: 'sift', overrides: {} };
  if (!raw || typeof raw !== 'object' || (raw as { version?: unknown }).version !== 2) return fallback;
  const { preset, overrides } = raw as { preset?: unknown; overrides?: unknown };
  const clean: Keymap = {};
  if (overrides && typeof overrides === 'object') {
    for (const [id, keys] of Object.entries(overrides)) {
      if (
        (knownIds.has(id) || isOwn(id)) &&
        Array.isArray(keys) &&
        keys.every((k) => typeof k === 'string' && k)
      ) {
        clean[id] = keys as string[];
      }
    }
  }
  return {
    version: 2,
    preset: typeof preset === 'string' && preset in presets ? (preset as PresetName) : 'sift',
    overrides: clean,
  };
}

/** An action the user made; its key is kept whatever preset they choose. */
const isOwn = (id: string) => id.startsWith('global:own-');
const ownKeys = (overrides: Keymap): Keymap =>
  Object.fromEntries(Object.entries(overrides).filter(([id]) => isOwn(id)));

const scopeOf = (id: string) => id.slice(0, id.indexOf(':'));

/**
 * Whether two actions can compete for one key. The reader deliberately shadows
 * the list, so only the same scope or the global scope is a conflict.
 */
export function scopesClash(a: string, b: string): boolean {
  const [x, y] = [scopeOf(a), scopeOf(b)];
  return x === y || x === 'global' || y === 'global';
}

/** The action that would lose `key` if `id` took it. */
export function findConflict(map: Keymap, id: string, key: string): string | null {
  for (const other of Object.keys(map)) {
    if (other !== id && scopesClash(id, other) && map[other].includes(key)) return other;
  }
  return null;
}

/** What choosing a preset leaves: its keys, except those the user's own actions hold. */
function startFrom(preset: PresetName, overrides: Keymap): Keymap {
  const own = ownKeys(overrides);
  const next: Keymap = { ...own };
  const map = resolveKeymap(preset, {});
  for (const [id, keys] of Object.entries(own)) {
    for (const other of Object.keys(map)) {
      const held = next[other] ?? map[other];
      if (scopesClash(id, other) && held.some((k) => keys.includes(k))) {
        next[other] = held.filter((k) => !keys.includes(k));
      }
    }
  }
  return next;
}

export interface KeyChange {
  id: string;
  title: string;
  before: string[];
  after: string[];
}

/** Every action whose keys choosing `preset` would change. */
export function presetChanges(keymap: Keymap, overrides: Keymap, preset: PresetName): KeyChange[] {
  const next = resolveKeymap(preset, startFrom(preset, overrides));
  return actionCatalog.flatMap((a) => {
    const id = actionId(a);
    const [before, after] = [keymap[id] ?? [], next[id] ?? []];
    return before.join('\n') === after.join('\n') ? [] : [{ id, title: a.title, before, after }];
  });
}

export const useKeymapStore = create<State>((set, get) => {
  const apply = (preset: PresetName, overrides: Keymap) => {
    const keymap = resolveKeymap(preset, overrides);
    engine.register(toBindings(keymap));
    set({ preset, overrides, keymap });
  };
  const commit = async (preset: PresetName, overrides: Keymap) => {
    apply(preset, overrides);
    await call('shortcuts_set', { keymap: { version: 2, preset, overrides } satisfies StoredKeymap });
  };
  return {
    preset: 'sift',
    overrides: {},
    keymap: siftKeymap,
    load: async () => {
      // Defaults first: shortcuts work even if the stored map cannot be read.
      apply(get().preset, get().overrides);
      try {
        const stored = parseStoredKeymap(await call('shortcuts_get'));
        apply(stored.preset, stored.overrides);
      } catch {
        /* keep the defaults */
      }
    },
    setPreset: (preset) => commit(preset, startFrom(preset, get().overrides)),
    restore: ({ preset, overrides }) => commit(preset, overrides),
    bind: (id, keys) => {
      const { preset, overrides, keymap } = get();
      const next: Keymap = { ...overrides, [id]: keys };
      for (const key of keys) {
        for (const other of Object.keys(keymap)) {
          if (other === id || !scopesClash(id, other)) continue;
          const held = next[other] ?? keymap[other];
          if (held.includes(key)) next[other] = held.filter((k) => k !== key);
        }
      }
      return commit(preset, next);
    },
    reset: (id) => {
      const { preset, overrides } = get();
      if (!id) return commit(preset, startFrom(preset, overrides));
      const next = { ...overrides };
      delete next[id];
      return commit(preset, next);
    },
  };
});

/** The key shown next to an action, or undefined when it has none. */
export function primaryKey(id: string): string | undefined {
  return useKeymapStore.getState().keymap[id]?.[0];
}
