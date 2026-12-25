import { useUi } from '../../stores/uiStore';
import { useView } from '../../stores/viewStore';
import { useAi } from '../ai/aiStore';
import type { AiStatus } from '../ai/ipc';

const isOn = (status: AiStatus | null): boolean => status?.provider != null && status.prepareInbox;

/** Whether new mail is prepared, and the inbox knows what waits for the user. */
export const usePrepares = (): boolean => useAi((s) => isOn(s.status));
export const prepares = (): boolean => isOn(useAi.getState().status);

/** Show only what waits for the user. */
export function showWaiting(): void {
  useUi.getState().setUtility(null);
  useView.getState().setView({ kind: 'inbox', waiting: true });
}
