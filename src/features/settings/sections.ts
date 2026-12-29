import {
  Bell,
  Calendar,
  CircleUserRound,
  HardDrive,
  Inbox,
  Keyboard,
  ListFilter,
  MessageSquareText,
  Palette,
  RefreshCw,
  Shield,
  SlidersHorizontal,
  Star,
  Bot,
  Wrench,
  Zap,
  type LucideIcon,
} from 'lucide-react';
import type { SettingsTab } from '../../stores/uiStore';

export const SETTINGS_GROUPS: { name: string; tabs: SettingsTab[] }[] = [
  { name: 'Sift', tabs: ['General', 'Appearance', 'Shortcuts', 'Notifications'] },
  {
    name: 'Mail',
    tabs: ['Accounts', 'Inbox', 'VIPs', 'Rules', 'Actions', 'Snippets', 'Calendar', 'AI'],
  },
  { name: 'This computer', tabs: ['Privacy', 'Storage', 'Updates', 'Advanced'] },
];

export const sectionIcons: Record<SettingsTab, LucideIcon> = {
  General: SlidersHorizontal,
  Appearance: Palette,
  Inbox,
  Accounts: CircleUserRound,
  AI: Bot,
  Calendar,
  Notifications: Bell,
  VIPs: Star,
  Rules: ListFilter,
  Actions: Zap,
  Snippets: MessageSquareText,
  Shortcuts: Keyboard,
  Privacy: Shield,
  Storage: HardDrive,
  Updates: RefreshCw,
  Advanced: Wrench,
};
