import { expect, test } from './fixture/test';
import { fixtureCalls, persistedThread, pressList, revealRow } from './fixture/helpers';

/** UI-01 (P3.1): one small mark per row says both "unread" and whose account it is. */
test('UI-01 unified list: the unread dot has the colour of its account and touches nothing', async ({
  page,
  app,
}) => {
  await app.gotoApp();
  await app.ready();
  const read = (id: string) =>
    app.row(id).evaluate((row) => {
      const dot = row.querySelector('[data-testid="unread-indicator"]')!;
      const face = row.querySelector('.sift-avatar')!.getBoundingClientRect();
      const box = dot.getBoundingClientRect();
      const edge = row.getBoundingClientRect();
      return {
        colour: getComputedStyle(dot).backgroundColor,
        toAvatar: face.left - box.right,
        toEdge: box.left - edge.left,
      };
    });
  const blue = await read('blue-03');
  expect(blue.colour).toBe('rgb(47, 109, 246)');
  // In the middle between the edge of the highlight and the picture.
  expect(blue.toAvatar).toBeGreaterThanOrEqual(4);
  expect(blue.toEdge).toBeGreaterThanOrEqual(4);
  expect((await read('blue-00')).colour, 'a read row has no mark').toBe('rgba(0, 0, 0, 0)');

  const other = await page.evaluate(
    () =>
      window
        .__siftFixture!.control.threads('acc-b')
        .find((t) => t.unreadCount > 0 && t.labelIds.includes('INBOX'))!.id,
  );
  await revealRow(page, other);
  expect((await read(other)).colour).toBe('rgb(214, 69, 109)');
});

/**
 * UI-04 (P3.5): with one selected row and a different focused row, a command
 * must act on the selection, never on whatever the cursor happens to sit on.
 */
test('UI-04 selection wins over focus: archive acts on the selected row, not the focused one', async ({
  page,
  app,
}) => {
  await app.gotoApp();
  await app.ready();

  await (await revealRow(page, 'mixed-01')).click();
  await pressList(page, 'x'); // select mixed-01 (focus stays on it)
  await pressList(page, 'j'); // move focus to the next row without selecting it

  await expect(page.getByText('1 selected')).toBeVisible();
  await pressList(page, 'e');

  await expect(app.row('mixed-01')).toHaveCount(0);

  const archived = await persistedThread(page, 'mixed-01');
  const focused = await persistedThread(page, 'mixed-02');
  expect(archived.labelIds).not.toContain('INBOX');
  expect(focused.labelIds).toContain('INBOX');
});

/**
 * UI-02 (P3.2): reversed account responses must not let the slower click win.
 * Account A's thread_get is delayed past account B's, so a row that only
 * remembered the previous detail would render A's subject last.
 */
test('UI-02 reversed account responses: the reader shows the last clicked, account-qualified thread', async ({
  page,
  app,
}) => {
  await app.gotoApp();
  await app.ready();

  const { accountA, accountB } = await page.evaluate(() => window.__siftFixture!.ids);
  await page.evaluate(
    (ids) => {
      window.__siftFixture!.control.delayFor('thread_get', (args) =>
        args.accountId === ids.accountA ? 500 : 20,
      );
    },
    { accountA, accountB },
  );

  await app.row('blue-01').click(); // account A, answers last
  await (await revealRow(page, 'mixed-00')).click(); // account B, answers first
  await page.waitForTimeout(900);

  const heading = page.locator('h1');
  await expect(heading).toHaveText('Mixed 00');
  await expect(heading).not.toHaveText('Blue run 01');

  // Clicking back to A must show A: the reader is not stuck on the last winner.
  await (await revealRow(page, 'blue-01')).click();
  await expect(heading).toHaveText('Blue run 01', { timeout: 5000 });
});

test('unified scope merges accounts and narrowing to one account removes the other rows', async ({
  page,
  app,
}) => {
  await app.gotoApp();
  await app.ready();
  expect(await app.row('blue-00').count()).toBeGreaterThan(0);
  await revealRow(page, 'mixed-00');

  await page
    .getByRole('tablist', { name: 'Accounts' })
    .getByTitle(/ada@example\.test/)
    .click();
  await expect(app.row('mixed-00')).toHaveCount(0);
  expect(await app.row('blue-00').count()).toBeGreaterThan(0);

  await page
    .getByRole('tablist', { name: 'Accounts' })
    .getByTitle(/All accounts/)
    .click();
  await revealRow(page, 'mixed-00');

  const queries = await fixtureCalls(page, 'threads_query');
  const accountIds = queries.map((q) => (q.query as { accountIds: string[] }).accountIds.join(','));
  expect(accountIds).toContain('acc-a');
  expect(accountIds[accountIds.length - 1]).toBe('acc-a,acc-b');
});

/** What belongs to the account that was left does not stay under the new one. */
test('switching accounts leaves the other account’s label, labels and scheduled mail behind', async ({
  page,
  app,
}) => {
  await app.gotoApp();
  await app.ready();
  const tab = (id: string) => page.locator(`[data-account-tab="${id}"]`);
  const nav = page.getByRole('navigation', { name: 'Mailbox' });

  // One scheduled message, written from A.
  await tab('acc-a').click();
  await pressList(page, 'c');
  await page.getByLabel('To recipients').fill('ben@example.test');
  await page.keyboard.press('Enter');
  await page.getByTestId('send-later-trigger').click();
  await page.getByRole('menuitem', { name: 'Tomorrow 8:00' }).click();
  await expect(page.getByTestId('nav-send-later')).toBeVisible();

  await nav.getByText('Receipts').click();
  await tab('acc-b').click();
  await expect(nav.getByRole('button', { name: /^Inbox/ })).toHaveAttribute('aria-current', 'page');
  await expect(nav.getByText('Receipts')).toHaveCount(0);
  await expect(page.getByTestId('nav-send-later')).toHaveCount(0);

  // Something changes in the queue: that must not bring A's message in here.
  await pressList(page, 'x');
  await pressList(page, 'e');
  const archived = async () => JSON.stringify(await fixtureCalls(page, 'threads_action'));
  await expect.poll(archived).toContain('archive');
  await expect(page.getByTestId('nav-send-later')).toHaveCount(0);

  // A answers late, after B was chosen again.
  await page.evaluate(() =>
    window.__siftFixture!.control.delayFor('labels_list', (a) => (a.accountId === 'acc-a' ? 600 : 0)),
  );
  await tab('acc-a').click();
  await tab('acc-b').click();
  await page.waitForTimeout(900);
  await expect(nav.getByText('Receipts')).toHaveCount(0);
  await expect(nav.getByText('Client Work')).toHaveCount(1);
});
