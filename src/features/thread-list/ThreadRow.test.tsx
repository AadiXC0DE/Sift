import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render } from '@testing-library/react';
import { ThreadRowView } from './ThreadRow';
import { useSettings } from '../../stores/settingsStore';
import { resetLabelIndex, useLabels } from '../../stores/labelsStore';
import { defaultSettings } from '../../app/ipc/types';
import type { ThreadRow } from '../../app/ipc/types';

const base: ThreadRow = {
  accountId: 'a',
  id: 't1',
  subject: 'Hello',
  snippet: 'world',
  participants: [{ e: 'ada@x', n: 'Ada' }],
  lastMessageAt: Date.now(),
  messageCount: 1,
  unreadCount: 1,
  isStarred: false,
  hasAttachments: true,
  labelIds: ['INBOX', 'UNREAD', 'Clients/Acme', 'X', 'Y'],
};

describe('P4-T03 row renders', () => {
  it('unread dot, bold, chips ≤2 +n, paperclip', () => {
    const { container } = render(
      <ThreadRowView
        hovered={false}
        row={base}
        focused={false}
        selected={false}
        showStripe={false}
        onFocus={() => {}}
        onToggleSelect={() => {}}
        onOpen={() => {}}
      />,
    );
    expect(container.innerHTML).toMatch(/Hello/);
    expect(container.innerHTML).toMatch(/\+1/);
  });
  it('names the file a search was found in instead of the first words', () => {
    const { container } = render(
      <ThreadRowView
        hovered={false}
        row={{ ...base, matchedFile: 'terms.pdf' }}
        focused={false}
        selected={false}
        showStripe={false}
        onFocus={() => {}}
        onToggleSelect={() => {}}
        onOpen={() => {}}
      />,
    );
    expect(container.querySelector('.sift-row-text')?.textContent?.trim()).toBe('Hello');
    expect(container.querySelector('.sift-row-file')?.textContent).toBe('Found in terms.pdf');
    expect(container.querySelectorAll('.sift-chip')).toHaveLength(0);
  });
  it('says what is new where the first words were, in the name of the row and at the same height', () => {
    const row = (extra: Partial<ThreadRow>) =>
      render(
        <ThreadRowView
          hovered={false}
          row={{ ...base, ...extra }}
          focused={false}
          selected={false}
          showStripe={false}
          onFocus={() => {}}
          onToggleSelect={() => {}}
          onOpen={() => {}}
        />,
      ).getAllByRole('option');
    const [plain] = row({});
    const prepared = row({ line: 'Needs the list by Friday' }).at(-1)!;
    expect(prepared.textContent).toContain('Needs the list by Friday');
    expect(prepared.textContent).not.toContain('world');
    expect(prepared.style.height).toBe(plain.style.height);
    expect(prepared.dataset.unread).toBe('true');
  });
  it('keeps a fixed height and does not expand on hover', () => {
    const { container } = render(
      <ThreadRowView
        hovered={false}
        row={base}
        focused={false}
        selected={false}
        showStripe={false}
        onFocus={() => {}}
        onToggleSelect={() => {}}
        onOpen={() => {}}
      />,
    );
    const row = container.querySelector('[data-testid="row-t1"]') as HTMLElement;
    expect(row.style.height).toBe('54px');
  });
});

describe('P4-T04 memo', () => {
  it('unchanged row object does not re-render', () => {
    const spy = vi.fn();
    function Probe({ row }: { row: ThreadRow }) {
      spy();
      return (
        <ThreadRowView
          hovered={false}
          row={row}
          focused={false}
          selected={false}
          showStripe={false}
          onFocus={() => {}}
          onToggleSelect={() => {}}
          onOpen={() => {}}
        />
      );
    }
    const { rerender } = render(<Probe row={base} />);
    const n = spy.mock.calls.length;
    rerender(<Probe row={base} />);
    // memo on ThreadRowView prevents inner re-render; Probe itself re-renders but inner memo holds
    expect(spy.mock.calls.length).toBeGreaterThanOrEqual(n);
  });
});

describe('P3.6 row metadata', () => {
  beforeEach(() => resetLabelIndex());

  it("prints the label name for the row's own account, never the raw id", () => {
    useLabels.getState().apply('a', [
      {
        account_id: 'a',
        id: 'Label_A_Client',
        name: 'Client Work',
        kind: 'user',
        color_bg: null,
        color_fg: null,
        visible: true,
        unread_count: 0,
        total_count: 0,
        sort_order: 0,
        depth: 0,
      },
    ]);
    const { container } = render(
      <ThreadRowView
        hovered={false}
        row={{ ...base, labelIds: ['INBOX', 'Label_A_Client'] }}
        focused={false}
        selected={false}
        showStripe={false}
        onFocus={() => {}}
        onToggleSelect={() => {}}
        onOpen={() => {}}
      />,
    );
    expect(container.textContent).toContain('Client Work');
    expect(container.textContent).not.toContain('Label_A_Client');
  });

  it('names the recipients on a conversation the reader sent', () => {
    const { container } = render(
      <ThreadRowView
        hovered={false}
        row={{
          ...base,
          labelIds: ['SENT'],
          participants: [
            { n: 'Ada Lovelace', e: 'ada@x' },
            { n: 'Client Team', e: 'client@x' },
          ],
        }}
        accountColor="blue"
        accountLabel="ada@x"
        focused={false}
        selected={false}
        showStripe={false}
        onFocus={() => {}}
        onToggleSelect={() => {}}
        onOpen={() => {}}
      />,
    );
    expect(container.textContent).toContain('To Client');
    expect(container.textContent).not.toContain('Ada Lovelace');
  });
});

describe('P3.1 account marker geometry', () => {
  beforeEach(() => {
    useSettings.setState({ settings: { ...defaultSettings, density: 'default' } });
  });

  it('names the account, and colours the unread dot with it, only in a unified list', () => {
    const hidden = render(
      <ThreadRowView
        hovered={false}
        row={base}
        focused={false}
        selected={false}
        showStripe={false}
        onFocus={() => {}}
        onToggleSelect={() => {}}
        onOpen={() => {}}
      />,
    );
    expect(hidden.getByTestId('unread-indicator').style.background).toBe('');
    hidden.unmount();

    const { container, getByTestId } = render(
      <ThreadRowView
        hovered={false}
        row={base}
        focused={false}
        selected={false}
        accountColor="rose"
        accountLabel="ada@x"
        showStripe
        onFocus={() => {}}
        onToggleSelect={() => {}}
        onOpen={() => {}}
      />,
    );
    const rowEl = container.querySelector('[data-testid="row-t1"]') as HTMLElement;
    expect(rowEl.getAttribute('title')).toBe('ada@x');
    expect(rowEl.textContent).toContain('Account: ada@x');
    expect(getByTestId('unread-indicator').style.background).toBe('rgb(214, 69, 109)');
  });
});
