import { create } from 'zustand';
import { useUi } from '../../stores/uiStore';

/** A sentence about mail to come, on its way from the command palette to the form. */
export const useRuleWish = create<{ wish: string | null }>(() => ({ wish: null }));

/** Open the form with what a sentence says. The user reads and saves it there. */
export function describeRule(wish: string): void {
  useRuleWish.setState({ wish });
  useUi.getState().openSettings('Rules');
}
