import { create } from 'zustand';
import { useAccounts } from '../../stores/accountsStore';

/** Asks the open conversation to show who wrote it; sent by the palette. */
export const ABOUT_SENDER = 'sift:about-sender';

/** Which card is open: one at a time, on one name. */
export const usePersonCard = create<{ open: string | null }>(() => ({ open: null }));

export const cardId = (messageId: string, email: string): string => `${messageId}/${email.toLowerCase()}`;

export const isMine = (email: string): boolean =>
  useAccounts.getState().accounts.some((a) => a.email.toLowerCase() === email.toLowerCase());
