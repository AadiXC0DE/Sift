import { useSettings } from '../stores/settingsStore';

/** The sizes the whole window can have, in percent. */
export const SCALES = [90, 100, 110, 125, 150];

/** One size up or down. */
export function changeScale(by: 1 | -1): void {
  const { settings, set } = useSettings.getState();
  const at = SCALES.indexOf(settings.interfaceScale);
  const next = SCALES[(at < 0 ? 1 : at) + by];
  if (next) void set({ interfaceScale: next });
}
