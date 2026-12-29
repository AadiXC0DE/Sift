import { expect, test } from './fixture/test';
import { fixtureCalls, outbox } from './fixture/helpers';

type Page = import('@playwright/test').Page;

const ENTRY = '/e2e/fixture/index.e2e.html';

async function open(page: Page, query = '?scenario=demo&ai=1'): Promise<void> {
  await page.goto(`${ENTRY}${query}`);
  await page.locator('[role=option]').first().waitFor();
  // Calendars and the AI are read once the app is idle.
  for (const command of ['calendar_status', 'ai_status'])
    await expect
      .poll(() => page.evaluate((c) => window.__siftFixture!.control.callCount(c), command))
      .toBeGreaterThan(0);
}
const message = async (page: Page, thread: string) => {
  await page.locator(`[data-testid="row-${thread}"]`).click();
  return page.getByRole('region', { name: 'Invitation' }).last();
};
const agenda = async (page: Page) => {
  await page.keyboard.press('g');
  await page.keyboard.press('w');
  const view = page.locator('.sift-agenda');
  await expect(view).toBeVisible();
  return view;
};

test('an invitation is answered, taken back and answered differently', async ({ page }) => {
  await open(page);
  const card = await message(page, 'w-invite');
  await expect(card).toContainText('Offsite planning');
  await expect(card).toContainText('New');
  await expect(card).toContainText('Priya Raman, priya@harborstudio.example');
  await expect(card).toContainText('Tomás Rey accepted. Leila Haddad declined.');
  await card.getByRole('button', { name: 'Join Google Meet' }).click();
  expect(await page.evaluate(() => window.__siftFixture!.control.openedUrls())).toContain(
    'https://meet.google.com/off-site-may',
  );

  await card.getByRole('button', { name: 'Yes', exact: true }).click();
  await expect(card.getByRole('button', { name: 'Yes', exact: true })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await expect(card).toContainText('You accepted.');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(card.getByRole('button', { name: 'Yes', exact: true })).toHaveAttribute(
    'aria-pressed',
    'false',
  );
  expect((await outbox(page)).map((o) => o.state)).toEqual(['cancelled']);

  await card.getByRole('button', { name: 'Maybe' }).click();
  await expect(card).toContainText('You said maybe.');
  await card.getByRole('button', { name: 'No', exact: true }).click();
  await expect(card).toContainText('You declined.');
  // The answer that had not left yet was replaced, so one mail goes out.
  expect((await outbox(page)).filter((o) => o.state === 'pending')).toHaveLength(1);
  const [asked] = await fixtureCalls(page, 'invitation_answer');
  expect(asked).toMatchObject({ messageId: 'w-invite-1', answer: 'accepted', timezone: 'UTC' });

  // It is still known when the conversation is opened again.
  await page.locator('[data-testid="row-w-contract"]').click();
  await expect(page.getByRole('region', { name: 'Invitation' })).toHaveCount(0);
  await expect(await message(page, 'w-invite')).toContainText('You declined.');
});

test('a changed invitation says what was before, and the old one points to it', async ({ page }) => {
  await open(page);
  const card = await message(page, 'w-kickoff');
  await expect(card).toContainText('Changed');
  await expect(card).toContainText(/Tuesday, January 20.*Before: Monday, January 19/);
  await page.locator('[data-testid="msg-w-kickoff-1"]').click();
  const old = page.getByRole('region', { name: 'Invitation' }).first();
  await expect(old).toContainText('A newer message changed this invitation.');
  await expect(old.getByRole('button', { name: 'Yes', exact: true })).toHaveCount(0);
});

test('states that cannot be answered say why', async ({ page }) => {
  await open(page);
  const patch = (change: object) =>
    page.evaluate((c) => window.__siftFixture!.control.calendar.patchInvitation('w-invite-1', c), change);
  const reopened = async () => {
    await page.locator('[data-testid="row-w-contract"]').click();
    return message(page, 'w-invite');
  };
  await patch({ kind: 'cancel', canAnswer: false });
  await expect(await reopened()).toContainText('Cancelled');
  await patch({ kind: 'request', invited: null });
  await expect(await reopened()).toContainText('None of your addresses is on the guest list.');
  await patch({ canAnswer: true, answer: 'accepted', delivery: 'failed', invited: 'x@y.example' });
  const card = await reopened();
  await expect(card.getByRole('alert')).toContainText('Your answer wasn’t sent.');
  await expect(card.getByRole('button', { name: 'Yes', exact: true })).toBeEnabled();
});

test('the agenda shows the week, now, and an event with its call', async ({ page }) => {
  await open(page);
  await expect(page.getByTestId('nav-calendar')).toBeVisible();
  const view = await agenda(page);
  const today = view.getByRole('region', { name: 'Today' });
  // The line stands between what is over and what is next.
  await expect(today.locator('li').nth(2)).toHaveAttribute('aria-label', 'Now, 12:00 PM');
  await expect(today.locator('.sift-agenda-row[data-over]')).toHaveCount(2);
  // Eight days, and what mail says about later ones.
  await expect(view.getByRole('region')).toHaveCount(9);
  await expect(view).toContainText('Nothing planned');

  const row = today.getByRole('button', { name: /Booking screens with Tern/ });
  await row.focus();
  await page.keyboard.press('Enter');
  await expect(row).toHaveAttribute('aria-expanded', 'true');
  await expect(today).toContainText('Decide what goes into the next build.');
  await today.getByRole('button', { name: 'Join Zoom' }).click();
  expect(await page.evaluate(() => window.__siftFixture!.control.openedUrls())).toContain(
    'https://us02web.zoom.us/j/5550100200',
  );

  await page.evaluate(() =>
    window.__siftFixture!.control.calendar.breakCalendar('The calendar can’t be reached right now.'),
  );
  await expect(view.getByRole('status')).toContainText('Studio: The calendar can’t be reached right now.');
  await expect(today).toContainText('Choir');
  await page.getByTestId('nav-calendar').click();
  await expect(view).toHaveCount(0);
});

test('what is on says how long it still takes, and its call is one press away', async ({ page }) => {
  await open(page);
  const at = (time: string) =>
    page.evaluate(
      (t) => {
        (window as unknown as { __SIFT_CLOCK__: { now: number } }).__SIFT_CLOCK__.now = t;
      },
      Date.parse(`2026-01-15T${time}:00Z`),
    );
  await at('11:20');
  const view = await agenda(page);
  const today = view.getByRole('region', { name: 'Today' });
  await expect(today.getByRole('button', { name: /Booking screens with Tern 25 min left/ })).toBeVisible();
  // The gap after it is said, not the one before the day began.
  await expect(today.locator('.sift-agenda-free')).toHaveText([
    /11:45 AM\s*Free until 3:00 PM/,
    /Free until 7:00 PM/,
  ]);
  await today.getByRole('button', { name: 'Join Booking screens with Tern' }).click();
  expect(await page.evaluate(() => window.__siftFixture!.control.openedUrls())).toContain(
    'https://us02web.zoom.us/j/5550100200',
  );
});

test('the week above the days leads to each of them, and back to today', async ({ page }) => {
  await open(page);
  const view = await agenda(page);
  const week = view.getByRole('group', { name: 'Week' });
  const today = week.getByRole('button', { name: /^Thursday, January 15, 4 things/ });
  await expect(today).toHaveAttribute('aria-current', 'date');
  await expect(view.getByRole('button', { name: 'Today', exact: true })).toHaveCount(0);

  await today.focus();
  await page.keyboard.press('ArrowRight');
  await expect(week.getByRole('button', { name: /^Friday, January 16/ })).toBeFocused();
  await expect(week.getByRole('button', { name: /^Friday, January 16/ })).toHaveAttribute(
    'aria-pressed',
    'true',
  );

  await view.getByRole('button', { name: 'Next week' }).click();
  await expect(week.getByRole('button')).toHaveCount(7);
  await expect(week.getByRole('button', { name: /January 19/ })).toBeVisible();
  await expect(view.getByRole('region', { name: 'Today' })).toHaveCount(0);
  await expect(view.getByRole('region', { name: /January 19/ })).toContainText('Leila is away');

  await view.getByRole('button', { name: 'Today', exact: true }).click();
  await expect(today).toHaveAttribute('aria-pressed', 'true');
  await expect(view.getByRole('region', { name: 'Today' })).toContainText('Choir');
  // A day that is over can be looked at too.
  await week.getByRole('button', { name: /^Wednesday, January 14/ }).click();
  await expect(view.getByRole('region', { name: /January 14/ })).toContainText('Nothing planned');
});

test('preparing is asked for, and its sources open', async ({ page }) => {
  await open(page);
  const view = await agenda(page);
  await view.getByRole('button', { name: /Booking screens with Tern/ }).click();
  expect(await page.evaluate(() => window.__siftFixture!.control.ai.tasks())).toHaveLength(0);
  await view.getByRole('button', { name: 'Prepare' }).click();
  const prepared = view.getByRole('region', { name: 'Prepare' });
  await expect(prepared).toContainText('It can miss things.');
  await expect(prepared.getByRole('heading', { name: 'You said you would' })).toBeVisible();
  await prepared.locator('.sift-ai-rows button').first().click();
  await expect(page.locator('.sift-reader-head h1')).toContainText('Notes on the booking screens');
  const tasks = await page.evaluate(() => window.__siftFixture!.control.ai.tasks());
  expect(tasks).toMatchObject([{ kind: 'prepare', event: { calendarId: 'demo', uid: 'demo-1' } }]);
  // Without others there is nobody to look up.
  await view.getByRole('button', { name: /Choir/ }).click();
  await expect(view.getByRole('button', { name: 'Prepare' })).toHaveCount(0);
});

test('free times go into an answer as text', async ({ page }) => {
  await open(page);
  await page.locator('[data-testid="row-w-contract"]').click();
  await page.keyboard.press('Meta+k');
  await expect(page.getByPlaceholder(/^Search, ask/)).toBeFocused();
  await page.keyboard.type('offer times');
  await page.keyboard.press('Enter');
  const bar = page.getByRole('group', { name: 'Offer times' });
  await expect(bar.getByRole('checkbox')).toHaveCount(4);
  await bar.getByRole('combobox').selectOption('120');
  await expect(bar.getByRole('checkbox')).toHaveCount(4);
  await bar.getByRole('checkbox').first().uncheck();
  await bar.getByRole('button', { name: 'Insert' }).click();
  const text = page.locator('.sift-editor .ProseMirror');
  await expect(text).toContainText('Monday, January 19: ');
  await expect(text).not.toContainText('Friday, January 16');
  await expect(text).toContainText('Time zone: UTC (UTC+0)');
  await expect(bar).toHaveCount(0);
  await page.getByRole('button', { name: 'Offer times' }).click();
  await expect(bar).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(bar).toHaveCount(0);
  await expect(text).toBeVisible();
});

test('a calendar is added by its address, which is never shown again', async ({ page }) => {
  await open(page, '?ai=1');
  await expect(page.getByTestId('nav-calendar')).toHaveCount(0);
  const view = await agenda(page);
  await view.getByRole('button', { name: 'Add a calendar' }).click();
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  const address = dialog.getByLabel('Private address');
  await expect(address).toHaveAttribute('type', 'password');
  await address.fill('http://calendar.example/private-abc/basic.ics');
  await address.press('Enter');
  await expect(dialog.getByRole('alert')).toContainText('https://');
  await address.fill('https://calendar.example/private-abc/basic.ics');
  await dialog.getByLabel('Name of the new calendar').fill('Work');
  await dialog.getByRole('button', { name: 'Add', exact: true }).click();
  await expect(dialog.getByLabel('Calendar name')).toHaveValue('Work');
  await expect(address).toHaveValue('');
  expect(await page.content()).not.toContain('private-abc');

  await dialog.getByLabel('Color of Work').selectOption('green');
  await dialog.getByRole('button', { name: 'Friday' }).click();
  await dialog.getByLabel('Start of the day').selectOption({ label: '8:00 AM' });
  await expect(dialog.getByRole('button', { name: 'Friday' })).toHaveAttribute('aria-pressed', 'false');
  expect((await fixtureCalls(page, 'calendar_hours_set')).at(-1)).toMatchObject({
    hours: { days: [1, 2, 3, 4], start: 480 },
  });

  await page.keyboard.press('Escape');
  await expect(view.getByRole('region', { name: 'Today' })).toContainText('Choir');
  await expect(page.getByTestId('nav-calendar')).toBeVisible();
  await page.keyboard.press('Meta+,');
  await dialog.getByRole('button', { name: 'Remove' }).click();
  await dialog.getByRole('button', { name: 'Remove from Sift' }).click();
  await expect(dialog.getByLabel('Calendar name')).toHaveCount(0);
});
