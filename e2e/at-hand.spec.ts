import path from 'node:path';
import { createRequire } from 'node:module';
import { expect, test } from './fixture/test';
import { FIXTURE_DB_KEY } from './fixture/dataset';
import { fixtureCalls, pressList } from './fixture/helpers';
import type { Fact } from '../src/features/at-hand/ipc';

type Page = import('@playwright/test').Page;

const ENTRY = '/e2e/fixture/index.e2e.html';
const axePath = createRequire(import.meta.url).resolve('axe-core/axe.min.js');

async function open(page: Page, query = '?scenario=demo'): Promise<void> {
  // No browser gives a test its clipboard without asking, so this is one.
  await page.addInitScript(() => {
    const copied: string[] = [];
    Object.assign(window, { copied });
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText: (text: string) => Promise.resolve(void copied.push(text)) },
    });
  });
  await page.goto(`${ENTRY}${query}`);
  await page.locator('[role=option]').first().waitFor();
}
const copied = (page: Page) => page.evaluate(() => (window as unknown as { copied: string[] }).copied);
const put = (page: Page, thread: string, facts: Fact[]) =>
  page.evaluate(([t, f]) => window.__siftFixture!.control.atHand.put(t as string, f as Fact[]), [
    thread,
    facts,
  ] as const);
const read = async (page: Page, thread: string) => {
  // The code is with the people in the demo, and the rest with the programs.
  const tab = thread === 'h-code' ? /^People/ : /^Notifications/;
  await page
    .getByRole('button', { name: tab })
    .or(page.getByRole('tab', { name: tab }))
    .first()
    .click();
  await page.locator(`[data-testid="row-${thread}"]`).click();
  return page.locator('.sift-hand-card');
};
const rowCode = (page: Page) => page.getByRole('button', { name: /^Copy the code/ });

async function axe(page: Page): Promise<void> {
  await page.addScriptTag({ path: path.resolve(axePath) });
  const found = await page.evaluate(async () => {
    type Result = { violations: { id: string; impact: string; nodes: { target: string[] }[] }[] };
    const { axe } = window as unknown as { axe: { run: (c: unknown, o: unknown) => Promise<Result> } };
    const { violations } = await axe.run(document, {
      runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa'] },
    });
    return violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(' ')).join(', ')}`);
  });
  expect(found).toEqual([]);
}

test('a code is copied from its row, by key and from the palette, without opening the mail', async ({
  page,
}) => {
  await open(page);
  await page.locator('[data-testid="row-w-offsite"]').click();
  const button = rowCode(page);
  await expect(button).toHaveText(/482 913/);
  await expect(button).toHaveCount(1);
  const before = await button.boundingBox();
  await button.click();
  expect(await copied(page)).toEqual(['482913']);
  await expect(button.locator('.sift-swap')).toHaveAttribute('data-on', 'true');
  expect(await button.boundingBox(), 'nothing moves').toEqual(before);
  await expect(button.locator('.sift-swap')).not.toHaveAttribute('data-on', 'true');
  await expect(page.getByRole('heading', { name: 'Offsite in May' })).toBeVisible();

  await pressList(page, 'Shift+C');
  await expect(page.getByText('Copied 482 913 from Nordhamn Bank')).toBeVisible();
  await page.keyboard.press('Meta+k');
  await page.getByPlaceholder(/./).last().fill('newest code');
  await page.keyboard.press('Enter');
  await expect.poll(() => copied(page)).toEqual(['482913', '482913', '482913']);
});

test('the button stands in its own row, in every density', async ({ page }) => {
  await open(page);
  for (const [density, snippetLines] of [
    ['default', 1],
    ['comfortable', 1],
    ['default', 2],
    ['compact', 1],
  ] as const) {
    await page.evaluate(
      ([key, patch]) => {
        const db = JSON.parse(localStorage.getItem(key)!) as { settings: object };
        localStorage.setItem(key, JSON.stringify({ ...db, settings: { ...db.settings, ...patch } }));
      },
      [FIXTURE_DB_KEY, { density, snippetLines }] as const,
    );
    await page.reload();
    const row = await page.locator('[data-testid="row-h-code"]').boundingBox();
    const room = await page.locator('[data-testid="row-h-code"] .sift-row-code').boundingBox();
    const button = await rowCode(page).boundingBox();
    expect(button, `${density} ${snippetLines}`).toEqual(room);
    expect(button!.y).toBeGreaterThan(row!.y);
    expect(button!.y + button!.height).toBeLessThan(row!.y + row!.height);
  }
});

test('a code that has expired is no longer offered', async ({ page }) => {
  await open(page);
  await expect(rowCode(page)).toBeVisible();
  await page.evaluate(() => {
    window.__siftFixture!.control.advanceClock(10 * 60_000);
    window.__siftFixture!.control.injectNewMail('work', 'late', 'One more thing');
  });
  await expect(rowCode(page)).toHaveCount(0);
  await pressList(page, 'Shift+C');
  await expect(page.getByText('No code came in the last few minutes.')).toBeVisible();
  const card = await read(page, 'h-code');
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect(card).toContainText('It expired at');
});

test('each mail leads with the one thing somebody needs from it', async ({ page }) => {
  await open(page);
  await expect(await read(page, 'h-code')).toContainText('Works until');

  const parcel = await read(page, 'h-parcel');
  await expect(parcel).toHaveAccessibleName('Parcel from Hearth & Loom');
  await expect(parcel).toContainText('Arrives tomorrow');
  await expect(parcel).toContainText('Linen tablecloth, sage');
  await expect(parcel).toContainText('ups.com');
  await parcel.getByRole('button', { name: 'Track' }).click();
  expect(await page.evaluate(() => window.__siftFixture!.control.openedUrls())).toEqual([
    'https://www.ups.com/track?tracknum=1Z999AA10123456784',
  ]);

  const flight = await read(page, 'h-flight');
  await expect(flight).toHaveAccessibleName('Flight AE 1166');
  await expect(flight.locator('.sift-hand-way')).toHaveText(
    /From 9:05 AM\s*Stockholm Arlanda\s*ARN\s*4 h 20 min\s*To 12:25 PM\s*Lisbon\s*LIS/,
  );
  await expect(flight.getByRole('listitem')).toHaveText(/1:15 PM\s*Lisbon → Stockholm Arlanda/);
  await flight.getByRole('button', { name: 'Copy reference' }).click();
  expect(await copied(page)).toEqual(['K7PWQX']);

  await expect(await read(page, 'h-table')).toContainText('7:30 PM');
  const bill = await read(page, 'h-bill');
  await expect(bill).toContainText('€84.20');
  await expect(bill).toContainText('Due in 3 days');
  await expect(bill.getByRole('button'), 'nothing here pays').toHaveText(['Not right?']);
});

test('what is not right goes away, and comes back with Undo', async ({ page }) => {
  await open(page);
  const card = await read(page, 'h-parcel');
  await card.getByRole('button', { name: 'Not right?' }).click();
  await expect(card).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(card).toHaveCount(1);
  expect((await fixtureCalls(page, 'at_hand_hide')).map((c) => [c.messageId, c.hidden])).toEqual([
    ['h-parcel-1', true],
    ['h-parcel-1', false],
  ]);
});

test('a ticket shows its code for a scanner', async ({ page }) => {
  await open(page);
  const card = await read(page, 'h-table');
  for (const format of ['qr', 'aztec', 'pdf417'] as const) {
    await put(page, 'h-table', [
      {
        kind: 'booking',
        what: 'event',
        name: 'Low Tide',
        place: 'Kulturhuset',
        start: { local: '2026-03-05T20:00', at: null },
        end: null,
        people: null,
        seat: null,
        reference: null,
        cancelled: false,
        barcode: { format, message: `E123456-${format}` },
      },
    ]);
    await card.getByRole('button', { name: 'Show ticket' }).click();
    const dialog = page.getByRole('dialog', { name: 'Low Tide' });
    await expect(
      dialog.getByRole('img', { name: 'The code of your ticket' }).locator('path'),
    ).not.toHaveCount(0);
    await page.keyboard.press('Escape');
    await expect(dialog).toHaveCount(0);
  }
});

test('trips, tables, parcels and bills stand in their day between the meetings', async ({ page }) => {
  await open(page);
  await expect
    .poll(() => page.evaluate(() => window.__siftFixture!.control.callCount('calendar_status')))
    .toBeGreaterThan(0);
  await page.getByTestId('nav-calendar').click();
  const agenda = page.locator('.sift-agenda');
  const tomorrow = agenda.getByRole('region', { name: 'Tomorrow' });
  await expect(tomorrow.getByRole('button', { name: /1:00 PM Linen tablecloth, sage/ })).toBeVisible();
  // In the order they happen, whatever they are from.
  const times = await tomorrow.locator('.sift-agenda-row .num').allTextContents();
  const minutes = times.map((t) => new Date(`2026-01-01 ${t}`).getTime());
  expect(minutes.length).toBeGreaterThan(2);
  expect(minutes).toEqual([...minutes].sort((a, b) => a - b));

  await expect(agenda.getByRole('button', { name: /^Due Halden Energy €84.20 to pay/ })).toBeVisible();
  await expect(agenda.getByRole('button', { name: /Osteria Lume Table for two/ })).toBeVisible();
  // The way back is more than a week away.
  await expect(
    agenda.getByRole('region', { name: 'Later' }).getByRole('button', { name: /Lisbon → Stockholm Arlanda/ }),
  ).toBeVisible();

  await agenda.getByRole('button', { name: /Stockholm Arlanda → Lisbon/ }).click();
  await expect(page.getByRole('heading', { name: 'Your flights to Lisbon' })).toBeVisible();
  await expect(agenda).toBeVisible();
});

test('without a calendar the entry comes with the first thing that has a day', async ({ page }) => {
  await open(page, '?scenario=default');
  await expect(page.getByTestId('nav-calendar')).toHaveCount(0);
  const thread = (await page.locator('[data-testid^="row-"]').first().getAttribute('data-testid'))!.slice(4);
  await put(page, thread, [
    {
      kind: 'bill',
      who: 'Bredband Syd',
      amount: '399',
      currency: 'SEK',
      day: '2026-01-16',
      number: null,
      paid: false,
    },
  ]);
  await page.getByTestId('nav-calendar').click();
  const agenda = page.locator('.sift-agenda');
  await expect(agenda.getByRole('region')).toHaveCount(1);
  await expect(agenda.getByRole('region', { name: 'Tomorrow' })).toContainText('SEK');
  await expect(agenda).not.toContainText('Nothing planned');
  await agenda.getByRole('button', { name: 'Add your calendar' }).click();
  await expect(page.getByRole('dialog', { name: 'Settings' })).toBeVisible();
});

test('old codes are archived together and come back with one undo', async ({ page }) => {
  await open(page, '?scenario=demo&ai=1&ready=1');
  await page.getByTestId('nav-for-you').click();
  const old = page.getByRole('region', { name: 'Old codes' });
  await expect(old.getByRole('listitem')).toHaveText([/Quillo\s*1 expired/, /Fernway\s*1 expired/]);
  await old.getByRole('checkbox', { name: /Fernway/ }).uncheck();
  await old.getByRole('checkbox', { name: /Fernway/ }).check();
  await old.getByRole('button', { name: 'Archive 2' }).click();
  await expect(old).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo (z)' }).click();
  await expect(old.getByRole('listitem')).toHaveCount(2);
});

test('one switch turns all of it off', async ({ page }) => {
  await open(page);
  const card = await read(page, 'h-code');
  await expect(card).toBeVisible();
  await page.keyboard.press('Meta+,');
  await page.getByRole('switch', { name: 'Show codes, parcels, trips and bills' }).click();
  await page.keyboard.press('Escape');
  await expect(card).toHaveCount(0);
  await expect(rowCode(page)).toHaveCount(0);
  expect((await fixtureCalls(page, 'settings_set')).at(-1)).toEqual({ patch: { atHand: false } });
});

test('a11y: codes, cards and the calendar', async ({ page }) => {
  await open(page);
  await read(page, 'h-code');
  await axe(page);
  await read(page, 'h-flight');
  await axe(page);
  await page.getByTestId('nav-calendar').click();
  await expect(page.locator('.sift-agenda [data-coming]').first()).toBeVisible();
  await axe(page);
});
