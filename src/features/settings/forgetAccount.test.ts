import { expect, it, vi } from 'vitest';
import { readRecent, writeRecent } from '../../stores/searchStore';
import { useSettings } from '../../stores/settingsStore';
import { forgetAccount } from './forgetAccount';

it('leaves no label names and no searches of a removed account', async () => {
  const set = vi.fn(() => Promise.resolve());
  const { settings } = useSettings.getState();
  const labelColors = { 'a1:Divorce': 'rose', 'a2:Travel': 'blue' };
  useSettings.setState({ settings: { ...settings, labelColors }, set });
  writeRecent(['from:lawyer']);
  await forgetAccount('a1');
  expect(readRecent()).toEqual([]);
  expect(set).toHaveBeenCalledWith({ labelColors: { 'a2:Travel': 'blue' } });
});
