import { invoke } from '@tauri-apps/api/core';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setPlatform } from '../lib/platform';
import { actionCatalog, actionId } from './actions';
import { presetNames, resolveKeymap, siftKeymap } from './defaults';
import { engine } from './engine';
import { formatShortcut } from './format';
import { findConflict, parseStoredKeymap, useKeymapStore } from './keymapStore';

const ids = new Set(actionCatalog.map(actionId));

describe('keymap data', () => {
  it('names every bound action and binds every named action', () => {
    expect(Object.keys(siftKeymap).filter((id) => !ids.has(id))).toEqual([]);
    expect([...ids].filter((id) => !siftKeymap[id])).toEqual([]);
  });

  it.each(presetNames.map((p) => p.value))('has no key claimed twice in the %s preset', (preset) => {
    const map = resolveKeymap(preset, {});
    const clashes = Object.entries(map).flatMap(([id, keys]) =>
      keys.map((key) => [id, key, findConflict(map, id, key)]).filter(([, , other]) => other),
    );
    expect(clashes).toEqual([]);
  });
});

describe('remapping', () => {
  beforeEach(async () => {
    vi.mocked(invoke).mockReset().mockResolvedValue(null);
    await useKeymapStore.getState().setPreset('sift');
  });

  it('takes the key from its previous action and saves only the difference', async () => {
    await useKeymapStore.getState().bind('list:archive', ['s']);
    const { keymap } = useKeymapStore.getState();
    expect(keymap['list:archive']).toEqual(['s']);
    expect(keymap['list:star']).toEqual([]);
    expect(engine.lookup('s', ['list'])?.action).toBe('archive');
    expect(engine.lookup('s', ['thread'])?.action).toBe('archive');
    expect(invoke).toHaveBeenLastCalledWith('shortcuts_set', {
      keymap: { version: 2, preset: 'sift', overrides: { 'list:archive': ['s'], 'list:star': [] } },
    });
  });

  it('restores one action', async () => {
    await useKeymapStore.getState().bind('list:archive', ['y']);
    await useKeymapStore.getState().reset('list:archive');
    expect(useKeymapStore.getState().keymap['list:archive']).toEqual(['e']);
  });

  it('loads a stored map and ignores unusable data', async () => {
    vi.mocked(invoke).mockResolvedValueOnce({
      version: 2,
      preset: 'gmail',
      overrides: { 'list:star': ['t'] },
    });
    await useKeymapStore.getState().load();
    expect(engine.lookup('y', ['list'])?.action).toBe('archive');
    expect(engine.lookup('t', ['list'])?.action).toBe('star');
    expect(parseStoredKeymap({ scopes: [], bindings: [] })).toMatchObject({ preset: 'sift', overrides: {} });
    expect(
      parseStoredKeymap({ version: 2, preset: 'nope', overrides: { bogus: ['a'], 'list:star': [1] } }),
    ).toMatchObject({ preset: 'sift', overrides: {} });
  });
});

describe('formatShortcut', () => {
  afterEach(() => setPlatform('macos'));
  it('prints what the keyboard says', () => {
    expect(formatShortcut('⌘⇧a')).toBe('⌘⇧A');
    expect(formatShortcut('g i')).toBe('g i');
    setPlatform('linux');
    expect(formatShortcut('⌘⇧a')).toBe('Ctrl+Shift+A');
    expect(formatShortcut('⌘↵')).toBe('Ctrl+Enter');
    expect(formatShortcut('⌘\\')).toBe('Ctrl+\\');
    expect(formatShortcut('#')).toBe('#');
    expect(formatShortcut('g i')).toBe('g i');
  });
});
