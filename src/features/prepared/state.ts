import { useAi } from '../ai/aiStore';
import type { AiStatus } from '../ai/ipc';

const isOn = (status: AiStatus | null): boolean => status?.provider != null && status.prepareInbox;

/** Whether new mail is prepared, and the inbox knows what waits for the user. */
export const usePrepares = (): boolean => useAi((s) => isOn(s.status));
export const prepares = (): boolean => isOn(useAi.getState().status);

/** Whether the AI has anything ready by itself, so “For you” is where to look. */
export const showsForYou = (): boolean => {
  const { status } = useAi.getState();
  return isOn(status) || (status?.provider != null && status.followUps) || status?.provider == null;
};
