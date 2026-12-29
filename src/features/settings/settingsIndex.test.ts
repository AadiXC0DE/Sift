import { describe, expect, it } from 'vitest';
import { SETTINGS_TABS } from '../../stores/uiStore';
import { SETTINGS_GROUPS } from './sections';
import { findSettings } from './settingsIndex';

const find = (q: string) => findSettings(q, SETTINGS_TABS).map((e) => `${e.tab}/${e.name}`);

describe('settings', () => {
  it('has every section in exactly one group', () => {
    expect(SETTINGS_GROUPS.flatMap((g) => g.tabs).sort()).toEqual([...SETTINGS_TABS].sort());
  });

  it('are found by name, by other words, and the name counts more', () => {
    expect(find('dens')[0]).toBe('Appearance/Density');
    expect(find('zoom')).toEqual(['Appearance/Size of everything']);
    expect(find('sou')[0]).toBe('Notifications/Sound');
    expect(find('rules')[0]).toBe('Rules/Rules');
    expect(find('superhuman')).toEqual(['Shortcuts/Start from']);
    expect(find('star or unstar')).toEqual(['Shortcuts/Star or unstar']);
    expect(find('')).toEqual([]);
    expect(find('qqq')).toEqual([]);
  });
});
