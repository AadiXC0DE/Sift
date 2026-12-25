import { createRequire } from 'node:module';
import { expect, test } from './fixture/test';
import { fixtureCalls } from './fixture/helpers';
import type { AiTask } from '../src/features/ai/ipc';

type Page = import('@playwright/test').Page;

async function open(page: Page, thread: string, query = '?scenario=demo&ai=1'): Promise<void> {
  await page.goto(`/e2e/fixture/index.e2e.html${query}`);
  await page.locator('[role=option]').first().waitFor();
  for (const command of ['calendar_status', 'ai_status'])
    await expect
      .poll(() => page.evaluate((c) => window.__siftFixture!.control.callCount(c), command))
      .toBeGreaterThan(0);
  await page.locator(`[data-testid="row-${thread}"]`).click();
  await expect(page.locator('.sift-message[data-open]').first()).toBeVisible();
}
const card = (page: Page) => page.getByRole('dialog', { name: /^About / });
const tasks = (page: Page): Promise<AiTask[]> =>
  page.evaluate(() => window.__siftFixture!.control.ai.tasks());
/** What a line says, by its label. */
const line = (page: Page, label: string) =>
  card(page)
    .locator('dl > div')
    .filter({ has: page.locator('dt').getByText(label, { exact: true }) })
    .locator('dd');

test('a name opens what is known, and every line leads to where it is', async ({ page }) => {
  await open(page, 'w-contract');
  await page.getByRole('button', { name: 'About Jonas Weber' }).click();
  await expect(card(page).getByRole('heading', { name: 'Jonas Weber' })).toBeVisible();
  await expect(card(page)).toContainText('jonas@brightline.example');
  await expect(line(page, 'Also')).toHaveText('jonas.weber@post.example');
  await expect(line(page, 'First mail')).toHaveText('January 13, 2026');
  await expect(line(page, 'They wrote')).toContainText('this message');
  await expect(line(page, 'Files')).toContainText('brightline-phase-2.pdf');
  // The open conversation is not listed: it is right there.
  const recent = line(page, 'Recent').getByRole('listitem');
  await expect(recent).toHaveCount(2);

  await line(page, 'You wrote').getByRole('button').click();
  await expect(card(page)).toHaveCount(0);
  await expect(page.locator('.sift-reader-head h1')).toHaveText('Plan for the second phase');
  // In one's own mail the name is that of the recipient, and the key finds it.
  await page.keyboard.press('i');
  await expect(card(page)).toHaveAccessibleName('About Jonas Weber');
  await line(page, 'Recent')
    .getByRole('button', { name: /kick-off/i })
    .click();
  await expect(page.locator('.sift-reader-head h1')).toContainText('Kick-off for the second phase');
});

test('Escape closes only the card and gives the focus back', async ({ page }) => {
  await open(page, 'w-contract');
  await page.keyboard.press('i');
  await expect(card(page)).toBeFocused();
  // Keys of the list do nothing behind it.
  await page.keyboard.press('e');
  await page.keyboard.press('Escape');
  await expect(card(page)).toHaveCount(0);
  await expect(page.locator('.sift-reader-head h1')).toHaveText('Contract for the second phase');
  expect(await fixtureCalls(page, 'threads_action')).toHaveLength(0);
  const name = page.getByRole('button', { name: 'About Jonas Weber' });
  await name.click();
  await expect(card(page)).toBeVisible();
  await name.click();
  await expect(card(page)).toHaveCount(0);
  // The rest of the line still folds the message.
  await page.locator('[data-testid="msg-w-contract-1"]').click();
  await expect(page.locator('.sift-message[data-open]')).toHaveCount(0);
});

test('a note is saved as it is typed, and gone when it is emptied', async ({ page }) => {
  await open(page, 'w-contract', '?scenario=demo');
  await page.keyboard.press('i');
  const note = card(page).getByRole('textbox', { name: 'Note' });
  await note.fill('Prefers a call');
  // Closed at once: what was typed is still saved.
  await page.keyboard.press('Escape');
  await page.keyboard.press('i');
  await expect(note).toHaveValue('Prefers a call');
  // Without an AI nothing offers one.
  await expect(card(page).getByRole('button', { name: /Suggest|open/ })).toHaveCount(0);
  await note.fill('');
  await expect
    .poll(async () => (await fixtureCalls(page, 'person_note_set')).at(-1))
    .toMatchObject({
      addresses: ['jonas@brightline.example', 'jonas.weber@post.example'],
      note: '',
    });
  await page.keyboard.press('Escape');
  await page.keyboard.press('i');
  await expect(note).toHaveValue('');
});

test('lines for the note are offered in grey and saved only when taken', async ({ page }) => {
  await open(page, 'w-contract');
  await page.keyboard.press('i');
  const note = card(page).getByRole('textbox', { name: 'Note' });
  await note.fill('Prefers a call');
  const suggest = card(page).getByRole('button', { name: 'Suggest from our mail' });
  const ghost = card(page).locator('.sift-ghost');
  await suggest.click();
  await expect(ghost).toContainText('Review every second Thursday');
  await expect(note).toHaveValue('Prefers a call');
  // The first Escape is for the offer, not for the card.
  await note.press('Escape');
  await expect(ghost).toHaveCount(0);
  await expect(card(page)).toBeVisible();
  await page.waitForTimeout(500);
  for (const call of await fixtureCalls(page, 'person_note_set')) expect(call.note).toBe('Prefers a call');

  await suggest.click();
  await expect(ghost).toContainText('Tab');
  await note.focus();
  await page.keyboard.press('Tab');
  const taken =
    'Prefers a call\nSecond phase starts 2 March 2026, for six weeks\nReview every second Thursday';
  await expect(note).toHaveValue(taken);
  await expect(note).toBeFocused();
  await expect.poll(async () => (await fixtureCalls(page, 'person_note_set')).at(-1)?.note).toBe(taken);
  await page.keyboard.press('ControlOrMeta+z');
  await expect(note).toHaveValue('Prefers a call');

  // Typing something else ends an offer.
  await suggest.click();
  await expect(ghost).toContainText('Tab');
  await note.press('End');
  await page.keyboard.type('!');
  await expect(ghost).toHaveCount(0);
});

test('what is open is asked once, with sources that open the message', async ({ page }) => {
  await open(page, 'w-contract');
  await page.keyboard.press('i');
  await card(page).getByRole('button', { name: 'Find what’s open' }).click();
  const answer = line(page, 'Open');
  await expect(answer).toContainText('Countersign the contract');
  await expect(answer).toContainText('Written by Claude');
  await page.keyboard.press('Escape');
  await page.keyboard.press('i');
  await expect(answer).toContainText('Countersign the contract');
  expect((await tasks(page)).filter((t) => t.kind === 'openWith')).toEqual([
    { kind: 'openWith', accountIds: ['work', 'home'], email: 'jonas@brightline.example' },
  ]);
  await answer.locator('.sift-cite').nth(1).click();
  await expect(card(page)).toHaveCount(0);
  await expect(page.locator('.sift-reader-head h1')).toContainText('Kick-off');
  // At that message, which is marked.
  await expect(page.locator('.sift-message[data-focused]').getByTestId('msg-w-kickoff-2')).toBeVisible();
});

test('the next meeting opens in the calendar', async ({ page }) => {
  await open(page, 'w-numbers');
  await page.getByRole('button', { name: 'About Samuel Osei' }).click();
  await expect(line(page, 'Meeting')).toContainText('Thursday, January 15, 3:00 – 4:00 PM');
  await line(page, 'Meeting').getByRole('button', { name: 'Quarter numbers' }).click();
  const agenda = page.locator('.sift-agenda');
  await expect(agenda.locator('.sift-agenda-details')).toContainText('Small meeting room');
});

test('an account that is off for AI offers none on its people', async ({ page }) => {
  await open(page, 'w-contract');
  await page.keyboard.press('Meta+,');
  const settings = page.getByRole('dialog', { name: 'Settings' });
  await settings.getByRole('button', { name: 'AI', exact: true }).click();
  await settings.getByRole('switch', { name: 'Use AI with nora@harborstudio.example' }).click();
  await page.keyboard.press('Escape');
  await expect(settings).toHaveCount(0);
  await page.keyboard.press('i');
  await expect(card(page).getByRole('textbox', { name: 'Note' })).toBeVisible();
  await expect(card(page).getByRole('button', { name: /Suggest|open/ })).toHaveCount(0);
});

for (const colorScheme of ['light', 'dark'] as const)
  test(`the card is readable for everybody (${colorScheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme });
    await page.setViewportSize({ width: 860, height: 640 });
    await open(page, 'w-contract');
    await page.keyboard.press('i');
    await card(page).getByRole('button', { name: 'Find what’s open' }).click();
    await expect(card(page)).toContainText('Written by');
    await card(page).getByRole('button', { name: 'Suggest from our mail' }).click();
    await expect(card(page).getByRole('button', { name: 'Use it' })).toBeVisible();
    // Inside the window, and nothing sticks out sideways.
    const box = (await card(page).boundingBox())!;
    expect(box.x >= 0 && box.x + box.width <= 860 && box.y >= 0 && box.y + box.height <= 640).toBe(true);
    expect(await card(page).evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
    await page.addScriptTag({ path: createRequire(import.meta.url).resolve('axe-core/axe.min.js') });
    const found = await page.evaluate(async () => {
      const { axe } = window as unknown as {
        axe: {
          run: (on: string, how: unknown) => Promise<{ violations: { id: string; nodes: unknown[] }[] }>;
        };
      };
      const how = { runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa'] } };
      return (await axe.run('.sift-person', how)).violations.map((v) => `${v.id} ${JSON.stringify(v.nodes)}`);
    });
    expect(found).toEqual([]);
  });
