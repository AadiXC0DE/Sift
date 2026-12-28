import path from 'node:path';
import { createRequire } from 'node:module';
import type { Page } from '@playwright/test';
import { expect, test } from './fixture/test';

const axePath = createRequire(import.meta.url).resolve('axe-core/axe.min.js');
const WISH =
  'When a client asks for an invoice, label it Invoices and have a reply ready that says it goes out on Friday';

const rows = (page: Page) => page.locator('[role=option]');
const row = (page: Page, id: string) => page.getByTestId(`row-${id}`);
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const control = (page: Page) => ({
  sift: (...ids: string[]) =>
    page.evaluate((all) => window.__siftFixture!.control.rulesInWords.sift(all), ids),
  fail: (why: string | null) => page.evaluate((w) => window.__siftFixture!.control.rulesInWords.fail(w), why),
  rules: () => page.evaluate(() => window.__siftFixture!.control.rules()),
});

async function open(page: Page, query = '?scenario=demo&ai=1') {
  await page.goto(`/e2e/fixture/index.e2e.html${query}`);
  await rows(page).first().waitFor();
}

async function openRules(page: Page) {
  await page.keyboard.press('Meta+,');
  await settings(page).getByRole('button', { name: 'Rules', exact: true }).click();
}

/** The rule of the sentence, tried and turned on. */
async function make(page: Page) {
  await openRules(page);
  const dialog = settings(page);
  await dialog.getByLabel('Describe a rule').fill(WISH);
  await dialog.getByRole('button', { name: 'Fill in' }).click();
  await dialog.getByRole('button', { name: 'Save and turn on' }).click();
  await expect(dialog.getByRole('switch', { name: 'Client invoices is on' })).toBeChecked();
}

/** Nothing that axe calls serious. */
async function isAccessible(page: Page) {
  await page.addScriptTag({ path: path.resolve(axePath) });
  const found = await page.evaluate(async () => {
    type Axe = {
      run: (
        on: string,
        how: unknown,
      ) => Promise<{ violations: { id: string; impact: string; nodes: { target: string[] }[] }[] }>;
    };
    const { axe } = window as unknown as { axe: Axe };
    const result = await axe.run('.sift-settings', {
      runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa'] },
    });
    return result.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(' ')}`);
  });
  expect(found).toEqual([]);
}

test('a sentence fills in the form, and trying it shows what fits and what it just missed', async ({
  page,
}) => {
  await open(page);
  await openRules(page);
  const dialog = settings(page);
  await dialog.getByLabel('Describe a rule').fill(WISH);
  await dialog.getByRole('button', { name: 'Fill in' }).click();

  await expect(dialog.getByLabel('About', { exact: true })).toHaveValue('a client who asks for an invoice');
  await expect(dialog.getByRole('combobox', { name: 'Label', exact: true })).toHaveValue('L-invoices');
  await expect(dialog.getByLabel('What the reply says')).toHaveValue('It goes out on Friday');
  await expect(dialog.getByText(/^While this rule is on, Claude gets each new message/)).toBeVisible();
  expect(await control(page).rules()).toHaveLength(0);

  await dialog.getByRole('button', { name: 'Try it on recent mail' }).click();
  await expect(dialog.getByText('It fits 1 of 40 recent conversations.')).toBeVisible();
  await expect(dialog.getByText('asks for the invoice for the booking screens')).toBeVisible();
  await expect(dialog.getByText('sends an invoice, doesn’t ask for one')).toBeVisible();

  // Right and wrong stay where they are, and go along the next time.
  await dialog.getByRole('button', { name: 'Wrong: Booking screens, order 4471' }).click();
  await expect(dialog.getByText('It fits 0 of 40 recent conversations.')).toBeVisible();
  await dialog.getByRole('button', { name: 'Right: Booking screens, order 4471' }).click();
  await dialog.getByRole('button', { name: 'Should fit: Print costs' }).click();
  await dialog.getByLabel('About', { exact: true }).fill('a client who asks for an invoice or sends one');
  await expect(dialog.getByText(/^It fits/)).toHaveCount(0);
  await dialog.getByRole('button', { name: 'Try it on recent mail' }).click();
  await expect(dialog.getByText('It fits 3 of 40 recent conversations.')).toBeVisible();
  await expect(dialog.getByText('Fits now: €1,840 due on Friday')).toBeVisible();
  const said = await page.evaluate(() => window.__siftFixture!.control.rulesInWords.said());
  expect(said).toEqual(
    expect.arrayContaining([
      { id: 'w-billing', fits: true },
      { id: 'w-costs', fits: true },
    ]),
  );
  // Nothing happened to any mail.
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  expect(await control(page).rules()).toHaveLength(0);
});

test('what a rule did is said where it did it, and one click takes it back', async ({ page }) => {
  await open(page);
  await make(page);
  await control(page).sift('w-billing', 'w-invoice', 'w-costs');
  const dialog = settings(page);
  await dialog.getByRole('button', { name: 'What Client invoices did' }).click();
  await expect(dialog.getByText('Added Invoices and wrote a reply')).toBeVisible();
  await expect(dialog.getByText('Because: asks for the invoice for the booking screens')).toBeVisible();
  // The way to the conversation.
  await dialog.getByRole('button', { name: /^Julia Stern/ }).click();
  await expect(dialog).toHaveCount(0);
  const line = page.locator('.sift-in-tab');
  await expect(line).toContainText(
    'Your rule “Client invoices” added Invoices and wrote a reply: asks for the invoice for the booking screens',
  );
  await expect(page.getByRole('button', { name: 'From your rule “Client invoices”' })).toBeVisible();

  // The reply waits for a yes. Nothing was sent.
  await page
    .getByRole('button', { name: /^For you/ })
    .first()
    .click();
  const item = page.getByTestId('for-you-w-billing');
  await expect(item).toContainText('goes out on Friday');
  await expect(item).toContainText('Written because of your rule “Client invoices”');
  await expect(item.getByRole('button', { name: 'Send', exact: true })).toBeVisible();

  await line.getByRole('button', { name: 'Undo what “Client invoices” did' }).click();
  await expect(line).toHaveCount(0);
  await expect(item).toHaveCount(0);
});

test('several things are undone at once, and what can’t be is said', async ({ page }) => {
  await open(page);
  await openRules(page);
  const dialog = settings(page);
  await dialog.getByRole('button', { name: 'New rule' }).click();
  await dialog.getByLabel('from anybody at').fill('brightline.example');
  await dialog.getByRole('combobox', { name: 'Action 1' }).selectOption('archive');
  await dialog.getByRole('button', { name: 'Save and turn on' }).click();
  await dialog.getByRole('switch').waitFor();
  await control(page).sift('w-contract', 'w-kickoff');
  await expect(dialog.getByRole('button', { name: /did$/ })).toHaveText('Did 2 things this week');
  await expect(row(page, 'w-contract')).toHaveCount(0);
  await dialog.getByRole('button', { name: /did$/ }).click();
  await dialog.getByRole('button', { name: 'Undo all' }).click();
  await expect(dialog.getByRole('alertdialog')).toContainText('Undo 2 things?');
  await dialog.getByRole('alertdialog').getByRole('button', { name: 'Undo all' }).click();
  await expect(dialog.getByText('Undone', { exact: true })).toHaveCount(2);
  await expect(page.getByText('Undid 2 things')).toBeVisible();
  await dialog.getByRole('button', { name: 'Rules', exact: true }).last().click();
  await expect(dialog.getByText('Nothing yet this week')).toBeVisible();

  await control(page).sift('w-contract');
  await page.evaluate(() =>
    window.__siftFixture!.control.rulesInWords.stays('w-contract', 'It is in Trash now.'),
  );
  await dialog.getByRole('button', { name: /did$/ }).click();
  await expect(dialog.getByText('Can’t be undone. It is in Trash now.').first()).toBeVisible();
});

test('a sentence about mail to come goes from the command palette to the form', async ({ page }) => {
  await open(page);
  await page.keyboard.press('Meta+k');
  await page.getByPlaceholder('Search, ask, or say what to do').fill(WISH);
  await page.keyboard.press('Enter');
  await expect(settings(page).getByLabel('About', { exact: true })).toHaveValue(
    'a client who asks for an invoice',
  );
  await settings(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(settings(page).getByLabel('Describe a rule')).toHaveValue('');
});

test('without an AI exact rules work, and the condition in words offers one', async ({ page }) => {
  await open(page, '?scenario=demo');
  await openRules(page);
  const dialog = settings(page);
  await expect(dialog.getByLabel('Describe a rule')).toHaveCount(0);
  await dialog.getByRole('button', { name: /^Receipts/ }).click();
  await dialog.getByRole('button', { name: 'Try it on recent mail' }).click();
  await expect(dialog.getByText(/^It fits \d+ of the newest \d+ conversations\.$/)).toBeVisible();
  await dialog.getByRole('button', { name: 'Save and turn on' }).click();
  await expect(dialog.getByRole('switch', { name: 'Receipts is on' })).toBeChecked();
  await expect(dialog.getByText(/^Rules in words/)).toHaveCount(0);

  await dialog.getByRole('button', { name: 'New rule' }).click();
  await dialog.getByRole('button', { name: 'Say what it is about' }).click();
  await expect(dialog.getByText(/^Connect an AI you already have/)).toBeVisible();
  await expect(dialog.getByRole('button', { name: 'Save and turn on' })).toBeDisabled();
  await page.screenshot({ path: 'test-results/rules/no-ai.png' });
  await dialog.getByRole('button', { name: 'Choose an AI' }).click();
  await expect(dialog.getByRole('button', { name: 'AI', exact: true })).toHaveAttribute('aria-current', /./);
});

test('a pause and another AI are said in the list, and mail stays where it was', async ({ page }) => {
  await open(page);
  await make(page);
  const dialog = settings(page);
  await control(page).fail('The AI is having problems.');
  await control(page).sift('w-billing');
  await expect(dialog.getByText('Paused, and catches up by itself')).toBeVisible();
  await expect(dialog.getByText(/^Rules in words are paused: The AI is having problems\./)).toBeVisible();
  await page.screenshot({ path: 'test-results/rules/paused.png' });
  await control(page).fail(null);
  await dialog.getByRole('button', { name: 'Try again' }).click();
  await expect(dialog.getByText(/^Claude reads for the rules in words\./)).toBeVisible();

  const show = (name: string) => dialog.getByRole('button', { name, exact: true }).click();
  await show('AI');
  await show('Disconnect');
  await dialog
    .locator('section', { has: page.getByRole('heading', { name: 'Codex', exact: true }) })
    .getByRole('button', { name: 'Connect' })
    .click();
  await expect(dialog.getByText('Using Codex')).toBeVisible();
  await show('Rules');
  await expect(dialog.getByText(/because Codex hasn’t been allowed to read for them/)).toBeVisible();
  await page.screenshot({ path: 'test-results/rules/other-ai.png' });
  await control(page).sift('w-billing');
  await expect(dialog.getByRole('button', { name: 'What Client invoices did' })).toHaveCount(0);
  await show('Let Codex read it');
  await expect(dialog.getByText(/^Codex reads for the rules in words\./)).toBeVisible();
});

test('a rule is made and put in order with the keyboard alone', async ({ page }) => {
  await open(page);
  await openRules(page);
  const dialog = settings(page);
  await dialog.getByRole('button', { name: 'New rule' }).focus();
  await page.keyboard.press('Enter');
  await expect(dialog.getByLabel('from anybody at')).toBeFocused();
  await page.keyboard.type('acme.com');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await expect(dialog.getByRole('button', { name: 'Say what it is about' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(dialog.getByLabel('About', { exact: true })).toBeFocused();
  await page.keyboard.type('a complaint');
  await dialog.getByRole('combobox', { name: 'Action 1' }).focus();
  await page.keyboard.type('star');
  await expect(dialog.getByRole('combobox', { name: 'Action 1' })).toHaveValue('star');
  await dialog.getByLabel('Name', { exact: true }).focus();
  await page.keyboard.type('Complaints');
  await page.keyboard.press('Enter');
  await expect(dialog.getByRole('switch', { name: 'Complaints is on' })).toBeChecked();
  await expect(dialog.getByRole('button', { name: 'New rule' })).toBeFocused();
  expect((await control(page).rules())[0].conditions).toEqual([
    { field: 'sender', op: 'domain', value: 'acme.com' },
    { field: 'about', op: 'means', value: 'a complaint' },
  ]);

  // A second one, which is moved in front of it.
  await page.keyboard.press('Enter');
  await page.keyboard.type('globex.com');
  await dialog.getByRole('combobox', { name: 'Action 1' }).selectOption('archive');
  await dialog.getByRole('button', { name: 'Save for later' }).click();
  const names = dialog.locator('.sift-rule-what b');
  await expect(names).toHaveText(['Complaints', 'From globex.com']);
  await dialog.getByRole('button', { name: 'More for From globex.com' }).click();
  await page.getByRole('menuitem', { name: 'Move up' }).click();
  await expect(names).toHaveText(['From globex.com', 'Complaints']);
});

for (const scheme of ['light', 'dark'] as const) {
  test(`it fits a narrow window at 125 %, and nothing is out of reach, ${scheme}`, async ({ page }) => {
    await page.setViewportSize({ width: 860, height: 700 });
    await page.emulateMedia({ colorScheme: scheme });
    await open(page);
    await openRules(page);
    // What a window of 860 px has left when everything is a quarter larger.
    await page.setViewportSize({ width: 688, height: 560 });
    const dialog = settings(page);
    await isAccessible(page);
    await dialog.getByLabel('Describe a rule').fill(WISH);
    await dialog.getByRole('button', { name: 'Fill in' }).click();
    await dialog.getByRole('button', { name: 'Add a condition' }).click();
    await dialog.getByRole('button', { name: 'Add a condition' }).click();
    await dialog.getByRole('button', { name: 'Add an action' }).click();
    await dialog.getByRole('combobox', { name: 'Action 3' }).selectOption('remind');
    await page.screenshot({ path: `test-results/rules/narrow-${scheme}.png` });
    const form = dialog.locator('.sift-rule');
    expect(await form.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
    await isAccessible(page);
    await dialog.getByRole('button', { name: 'Remove condition 2' }).click();
    await dialog.getByRole('button', { name: 'Remove condition 1' }).click();
    await dialog.getByRole('button', { name: 'Try it on recent mail' }).click();
    await expect(dialog.getByText(/^It fits/)).toBeVisible();
    await isAccessible(page);
    await dialog.getByRole('button', { name: 'Save and turn on' }).click();
    await dialog.getByRole('switch').waitFor();
    await control(page).sift('w-billing');
    await isAccessible(page);
    await dialog.getByRole('button', { name: /did$/ }).click();
    await expect(dialog.getByRole('button', { name: /^Undo:/ })).toBeVisible();
    await page.screenshot({ path: `test-results/rules/narrow-log-${scheme}.png` });
    await isAccessible(page);
  });
}
