import { toast } from 'sonner';
import { api } from '../../app/ipc/commands';
import type { GestureTarget } from '../../app/ipc/types';
import { readSiftError } from '../../lib/siftError';
import { useSettings } from '../../stores/settingsStore';
import { registerUndo, undoGesture } from '../actions/dispatch';

/** Mute conversations, which also archives them, or let their new mail back into the inbox. */
export async function setMuted(targets: GestureTarget[], muted: boolean): Promise<void> {
  try {
    const { gestureId, failures } = await api.mute_set({ gestureId: null, targets, muted });
    if (failures?.length) toast.error(failures[0].message);
    const many = targets.length > 1;
    if (!muted) {
      toast(many ? `${targets.length} conversations unmuted` : 'Unmuted. New messages come to your inbox.');
      return;
    }
    const label = many ? `${targets.length} conversations muted` : 'Muted';
    registerUndo(gestureId, label);
    toast(label, {
      action: { label: 'Undo (z)', onClick: () => void undoGesture(gestureId) },
      duration: useSettings.getState().settings.undoToastDuration * 1000 || 8000,
    });
  } catch (e) {
    toast.error(readSiftError(e).message);
  }
}
