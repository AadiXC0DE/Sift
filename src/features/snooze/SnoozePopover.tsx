import React from 'react';
import { Popover } from '../../ui/Popover';
import { SnoozeMenu } from './SnoozeMenu';

export function SnoozeButton({
  accountId,
  threadIds,
  trigger,
  open,
  onOpenChange,
  snoozed,
}: {
  accountId: string;
  threadIds: string[];
  trigger: React.ReactElement;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  snoozed?: boolean;
}) {
  const [selfOpen, setSelfOpen] = React.useState(false);
  const change = (next: boolean) => {
    setSelfOpen(next);
    onOpenChange?.(next);
  };
  return (
    <Popover trigger={trigger} open={open ?? selfOpen} onOpenChange={change}>
      <SnoozeMenu
        targets={threadIds.map((threadId) => ({ accountId, threadId }))}
        snoozed={snoozed}
        onDone={() => change(false)}
      />
    </Popover>
  );
}
