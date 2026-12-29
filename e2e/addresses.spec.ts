import path from 'node:path';
import { createRequire } from 'node:module';
import type { Page } from '@playwright/test';
import { expect, test } from './fixture/test';
import { fixtureCalls, sidebarView } from './fixture/helpers';
import type { Account, Draft } from '../src/app/ipc/types';

const axePath = createRequire(import.meta.url).resolve('axe-core/axe.min.js');
const NORA = 'nora@harborstudio.example';
const STUDIO = 'hello@harborstudio.example';

async function open(page: Page, more = '') {
  await page.goto(`/e2e/fixture/index.e2e.html?scenario=demo${more}`);
  await page.locator('[role=option]').first().waitFor();
}

/** Change what an account is like; the app hears of it as it would from Rust. */
const set = (page: Page, account: string, patch: Partial<Account>) =>
  page.evaluate(([id, p]) => window.__siftFixture!.control.addresses.set(id as string, p as object), [
    account,
    patch,
  ] as const);

const alone = async (page: Page) => {
  await set(page, 'work', { addresses: [] });
  await page.evaluate(() => window.__siftFixture!.control.calls());
};

async function settings(page: Page) {
  await page.keyboard.press('Meta+,');
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'Accounts', exact: true }).click();
  return dialog;
}

const from = (page: Page) => page.getByRole('combobox', { name: 'From' });
const menu = (page: Page) => page.getByRole('listbox', { name: 'From' });
const body = (page: Page) => page.locator('.sift-editor .tiptap');
const lastDraft = async (page: Page) =>
  ((await fixtureCalls(page, 'drafts_upsert')) as { draft: Draft }[]).at(-1)?.draft;

async function choose(page: Page, email: string) {
  await from(page).click();
  await menu(page).getByRole('option', { name: email }).click();
}

async function axe(page: Page) {
  await page.addScriptTag({ path: path.resolve(axePath) });
  const found = await page.evaluate(async () => {
    type Run = { violations: { id: string; nodes: { target: string[] }[] }[] };
    const { axe: engine } = window as unknown as { axe: { run: (c: unknown, o: unknown) => Promise<Run> } };
    const options = { runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21aa'] } };
    const { violations } = await engine.run(document, options);
    return violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(' ')).join(', ')}`);
  });
  expect(found).toEqual([]);
}

test('a new message can be from another address, with its name and signature', async ({ page }) => {
  await open(page);
  await page.keyboard.press('c');
  await expect(from(page)).toContainText(NORA);
  await body(page).click();
  await page.keyboard.press('Home');
  await page.keyboard.type('The rooms are free.');
  await choose(page, STUDIO);
  await expect(from(page)).toHaveText(`Harbor Studio ${STUDIO}`);
  await expect(body(page)).toContainText('Quayside 4');
  await expect(body(page)).toContainText('The rooms are free.');
  await expect(body(page)).not.toContainText('Nora Lindqvist');
  await expect.poll(async () => (await lastDraft(page))?.fromEmail).toBe(STUDIO);
  expect((await lastDraft(page))?.accountId).toBe('work');

  // What the user wrote into the signature is theirs.
  await body(page).getByText('Quayside 4').click();
  await page.keyboard.press('End');
  await page.keyboard.type(', third floor');
  await choose(page, 'nora.lindqvist@post.example');
  await expect(body(page)).toContainText('third floor');
  await expect.poll(async () => (await lastDraft(page))?.accountId).toBe('home');
});

test('the menu is used by keyboard, and Escape closes only the menu', async ({ page }) => {
  await open(page);
  await page.keyboard.press('c');
  await from(page).focus();
  await page.keyboard.press('Enter');
  await expect(menu(page)).toBeVisible();
  await expect(menu(page).getByRole('option')).toHaveCount(3);
  await axe(page);
  await page.keyboard.press('Escape');
  await expect(menu(page)).toHaveCount(0);
  await expect(page.getByLabel('Subject')).toBeVisible();
  await page.keyboard.press('Enter');
  // Nobody is as quick as a test.
  await expect(menu(page).getByRole('option').first()).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await expect(from(page)).toContainText(STUDIO);
});

test('a reply is from the address the mail came to and never to an own one', async ({ page }) => {
  await open(page);
  await page.locator('[data-testid="row-w-contract"]').click();
  await page.keyboard.press('r');
  await expect(from(page)).toContainText(NORA);
  await page.keyboard.press('Escape');

  await page.locator('[data-testid="row-w-billing"]').click();
  await page.keyboard.press('a');
  await expect(from(page)).toContainText(STUDIO);
  await expect(body(page)).toContainText('Quayside 4');
  await expect(page.getByLabel('Remove Julia Stern')).toBeVisible();
  await expect(page.locator('.sift-compose-row', { hasText: 'To' }).getByText(STUDIO)).toHaveCount(0);
});

test('For you sends from the address the mail came to, and says so', async ({ page }) => {
  await open(page, '&ai=1&ready=1');
  await page.getByTestId('nav-for-you').click();
  const item = page.getByTestId('for-you-w-offsite');
  await item.getByRole('button').first().click();
  await expect(item).toContainText(`From ${NORA}`);
});

test('one address: nothing to choose, and two quiet links', async ({ page }) => {
  await open(page);
  await alone(page);
  await set(page, 'home', { addresses: [] });
  const dialog = await settings(page);
  await expect(dialog.getByRole('button', { name: 'Add another address' })).toHaveCount(2);
  await expect(dialog.getByRole('list')).toHaveCount(0);

  await dialog.getByRole('button', { name: 'Name and signature' }).first().click();
  const form = dialog.getByRole('form', { name: `Edit ${NORA}` });
  await expect(form.getByLabel('Name')).toBeFocused();
  await form.getByLabel('Name').fill('Nora L.');
  const signature = form.getByRole('textbox', { name: `Signature of ${NORA}` });
  await expect(signature).toContainText('Harbor Studio');
  await signature.click();
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.type('Nora, ');
  await form.getByRole('button', { name: 'Link' }).click();
  await form.getByLabel('Link address').fill('harborstudio.example');
  await page.keyboard.press('Enter');
  await axe(page);
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form).toHaveCount(0);
  await expect(dialog.getByRole('button', { name: 'Name and signature' }).first()).toBeFocused();
  const [saved] = (await fixtureCalls(page, 'addresses_save')) as { change: object }[];
  expect(saved.change).toMatchObject({ email: NORA, name: 'Nora L.', isDefault: false });
  expect(JSON.stringify(saved.change)).toContain('https://harborstudio.example');
});

test('an address is added by hand, used for new mail, and taken out again', async ({ page }) => {
  await open(page);
  await alone(page);
  const dialog = await settings(page);
  await dialog.getByRole('button', { name: 'Add another address' }).first().click();
  let form = dialog.getByRole('form', { name: 'Add an address' });
  await form.getByRole('textbox', { name: 'Address' }).fill('sales@harborstudio');
  await form.getByRole('button', { name: 'Add', exact: true }).click();
  await expect(form.getByRole('alert')).toContainText('isn’t an email address');
  await form.getByRole('textbox', { name: 'Address' }).fill('sales@harborstudio.example');
  await form.getByLabel('Name').fill('Harbor sales');
  await form.getByRole('switch', { name: 'Write new mail from this address' }).click();
  await form.getByRole('button', { name: 'Add', exact: true }).click();
  const list = dialog.getByRole('list', { name: `Addresses of ${NORA}` });
  await expect(list.getByRole('listitem')).toHaveCount(2);
  await expect(list.getByRole('listitem').nth(1)).toContainText('For new mail');
  await axe(page);
  await page.keyboard.press('Escape');
  await page.keyboard.press('c');
  await expect(from(page)).toContainText('sales@harborstudio.example');
  await page.keyboard.press('Escape');

  const again = await settings(page);
  await again.getByRole('button', { name: /sales@harborstudio.example/ }).click();
  form = again.getByRole('form', { name: 'Edit sales@harborstudio.example' });
  await form.getByRole('button', { name: 'Remove address' }).click();
  const sure = again.getByRole('alertdialog', { name: 'Remove sales@harborstudio.example' });
  await expect(sure).toContainText('answered from your address for new mail');
  await sure.getByRole('button', { name: 'Remove from Sift' }).click();
  await expect(again.getByRole('list')).toHaveCount(0);
});

test('an address the user has sent from is one click away, or never again', async ({ page }) => {
  await open(page);
  await alone(page);
  await page.evaluate(() =>
    window.__siftFixture!.control.addresses.suggest([
      { email: 'press@harborstudio.example', name: 'Press' },
      { email: 'old@harborstudio.example', name: null },
    ]),
  );
  const dialog = await settings(page);
  await dialog.getByRole('button', { name: 'Not needed: old@harborstudio.example' }).first().click();
  await expect(dialog.getByText('old@harborstudio.example')).toHaveCount(1);
  await dialog.getByRole('button', { name: 'Add press@harborstudio.example' }).first().click();
  const form = dialog.getByRole('form', { name: 'Add an address' });
  await expect(form.getByLabel('Name')).toHaveValue('Press');
  await form.getByRole('button', { name: 'Add', exact: true }).click();
  await expect(dialog.getByRole('button', { name: /^press@/ })).toBeVisible();
});

test('with Google the list is Gmail’s and fills itself', async ({ page }) => {
  await open(page);
  await set(page, 'work', { addresses: [], auth_kind: 'oauth' });
  const dialog = await settings(page);
  await dialog.getByRole('button', { name: 'Add another address' }).first().click();
  await expect(dialog.getByRole('textbox', { name: 'Address' })).toHaveCount(0);
  await dialog.getByRole('button', { name: 'Look again' }).click();
  await expect(dialog.getByRole('status')).toContainText('Nothing new');
  await page.evaluate(() =>
    window.__siftFixture!.control.addresses.confirmedInGmail(['team@harborstudio.example']),
  );
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect(dialog.getByRole('button', { name: /^team@/ })).toBeVisible();
});

test('Gmail changing the address is said once, marked, and can be tried again', async ({ page }) => {
  await open(page);
  const changed = {
    email: STUDIO,
    name: 'Harbor Studio',
    signatureHtml: null,
    isDefault: false,
    gone: false,
    sentAs: NORA,
    told: false,
  };
  await set(page, 'work', { addresses: [changed] });
  const notice = page.getByText(`Gmail sent this as ${NORA}`);
  await expect(notice).toBeVisible();
  await expect(page.getByText(`Add ${STUDIO} in Gmail under Settings, Accounts, Send mail as`)).toBeVisible();
  await page.getByRole('button', { name: 'Open Gmail' }).click();
  const opened = await page.evaluate(() => window.__siftFixture!.control.openedUrls());
  expect(opened).toEqual([
    'https://mail.google.com/mail/?authuser=nora%40harborstudio.example#settings/accounts',
  ]);
  expect(await fixtureCalls(page, 'addresses_told')).toHaveLength(1);
  await page.reload();
  await page.locator('[role=option]').first().waitFor();
  await expect(notice).toHaveCount(0);

  await page.keyboard.press('c');
  await choose(page, STUDIO);
  await expect(page.getByText(`Gmail changed this address to ${NORA}`)).toBeVisible();
  await axe(page);
  await page.getByRole('button', { name: 'Try again' }).click();
  await expect(page.getByText(`Gmail changed this address to ${NORA}`)).toHaveCount(0);
});

test('a draft from an address that was taken out says so and keeps its text', async ({ page }) => {
  await open(page);
  await page.keyboard.press('c');
  await choose(page, STUDIO);
  await page.getByLabel('Subject').fill('Open house');
  await page.keyboard.press('Escape');
  await alone(page);
  await sidebarView(page, 'Drafts');
  await page.getByText('Open house').click();
  await expect(from(page)).toContainText(STUDIO);
  await expect(page.getByText('This address is no longer in Sift')).toBeVisible();
  await choose(page, NORA);
  await expect(page.getByText('This address is no longer in Sift')).toHaveCount(0);
  await expect(page.getByLabel('Subject')).toHaveValue('Open house');
});
