import { create } from 'zustand';
import { useView } from '../../stores/viewStore';

interface Target {
  accountId: string;
  threadId: string;
  messageId: string;
}

/** The message the reader should bring into view once its conversation is there. */
export const useShowMessage = create<{ target: Target | null }>(() => ({ target: null }));

/** Open a conversation at one of its messages. */
export function openMessage({ accountId, threadId, messageId }: Target): void {
  useShowMessage.setState({ target: { accountId, threadId, messageId } });
  useView.getState().setOpenThread({ accountId, threadId });
}
