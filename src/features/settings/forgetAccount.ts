import { writeRecent } from '../../stores/searchStore';
import { useSettings } from '../../stores/settingsStore';

/**
 * What an account leaves in the interface when it is removed: the names of its
 * labels, next to their colors, and what was searched for in its mail.
 */
export async function forgetAccount(id: string): Promise<void> {
  writeRecent([]);
  const { settings, set } = useSettings.getState();
  const all = Object.entries(settings.labelColors);
  const others = all.filter(([key]) => !key.startsWith(`${id}:`));
  if (others.length < all.length) await set({ labelColors: Object.fromEntries(others) });
}
