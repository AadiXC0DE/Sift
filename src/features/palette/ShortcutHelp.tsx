import React from 'react';
import { ShortcutList } from '../../keymap/ShortcutList';
import { Dialog } from '../../ui/Dialog';

export function ShortcutHelp({ open, onClose }: { open: boolean; onClose: () => void }) {
  return (
    <Dialog open={open} onClose={onClose} title="Keyboard shortcuts" width={560}>
      <div style={{ maxHeight: '60vh', overflowY: 'auto' }}>
        <ShortcutList />
      </div>
    </Dialog>
  );
}
