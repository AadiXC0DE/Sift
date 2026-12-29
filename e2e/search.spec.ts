import type { Page } from '@playwright/test';
import { E2E_ENTRY } from './fixture/entry';
import { expect, test } from './fixture/test';
import { fixtureCalls, loadedRowCount, scrollListTo } from './fixture/helpers';

const ROW_H = 54;

async function searchFor(page: Page, q: string): Promise<void> {
  const input = page.getByRole('combobox', { name: 'Search' });
  await input.click();
  await input.fill(q);
}

/**
 * SEARCH-03 (P7.3): 251 threads share one timestamp across two accounts. A
 * cursor that only carries the timestamp returns page one again; a cursor that
 * carries (timestamp, account, id) returns every hit exactly once.
 */
test('SEARCH-03 equal-timestamp results page exactly once across three pages', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();

  await searchFor(page, 'needle');
  await expect(page.getByRole('listbox', { name: /Results for/ })).toBeVisible();
  expect(await loadedRowCount(page, ROW_H)).toBe(100);

  await scrollListTo(page, 1);
  await expect.poll(() => loadedRowCount(page, ROW_H)).toBe(200);
  await scrollListTo(page, 1);
  await expect.poll(() => loadedRowCount(page, ROW_H)).toBe(251);

  const cursors = (await fixtureCalls(page, 'threads_query'))
    .filter((q) => (q.query as { view?: { kind?: string } })?.view?.kind === 'search')
    .map((q) => (q.query as { cursor?: string }).cursor);
  expect(cursors.filter(Boolean).length).toBeGreaterThanOrEqual(2);
  expect(new Set(cursors.filter(Boolean)).size).toBe(cursors.filter(Boolean).length);

  const seen = new Set<string>();
  for (let i = 0; i <= 20; i++) {
    await scrollListTo(page, i / 20);
    for (const id of await app.rowIds()) seen.add(id);
  }
  expect(seen.size, 'every equal-timestamp hit rendered exactly once').toBe(251);
  expect(seen.has('needle-a-000')).toBe(true);
  expect(seen.has('needle-b-124')).toBe(true);
});

test('SEARCH-03 local search returns only the seeded hits', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();

  await searchFor(page, 'invoice');
  await expect(page.getByRole('listbox', { name: /Results for/ })).toBeVisible();

  const ids = await app.rowIds();
  expect(ids).toContain('mixed-33');
  expect(ids.length).toBeGreaterThan(0);
  for (const id of ids) expect(id.startsWith('fill-') || id === 'mixed-33').toBe(true);
});

test('search: Escape clears the query and stops reporting a pending search', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();

  await page.evaluate(() => window.__siftFixture!.control.delay('search', 400));
  await searchFor(page, 'needle');
  await expect(page.getByRole('listbox', { name: /Results for/ })).toBeVisible();

  const input = page.getByRole('combobox', { name: 'Search' });
  await input.press('Escape');
  await expect(input).toHaveValue('');

  // Escape must not leave the "searching" state stuck: the list keeps its own
  // scope title rather than a stale pending flag.
  const calls = await fixtureCalls(page, 'search');
  await page.waitForTimeout(600);
  expect((await fixtureCalls(page, 'search')).length).toBe(calls.length);
});

/**
 * SEARCH-04 (P7.2) — clearing the field while a search is pending restores the
 * previous scope/anchor and never applies the cleared query: the query lives in
 * the search store, and the debounce is cancelled by the clear.
 */
test('SEARCH-04 clearing during a pending search restores the previous view', async ({ page, app }) => {
  await app.gotoApp();
  await app.ready();

  const input = page.getByRole('combobox', { name: 'Search' });
  await input.click();
  await input.fill('needle');
  await input.fill(''); // cleared before the 40ms debounce can settle
  await page.waitForTimeout(400);

  await expect(page.getByRole('listbox', { name: 'Inbox' })).toBeVisible();
  await expect(app.row('needle-a-000')).toHaveCount(0);
});

test('the search field offers filters, people and what was searched for before', async ({ page, app }) => {
  await page.goto(`${E2E_ENTRY}?scenario=demo&ready=1`);
  await app.ready();
  const input = page.getByRole('combobox', { name: 'Search' });
  const panel = page.getByRole('listbox', { name: 'Search suggestions' });
  const before = await page.getByTestId('list-scroller').boundingBox();

  await input.click();
  await expect(panel.getByRole('option', { name: 'Has a file' })).toBeVisible();
  await expect(input).toHaveAttribute('aria-expanded', 'true');
  expect(await page.getByTestId('list-scroller').boundingBox(), 'nothing moves').toEqual(before);

  // With the keys alone: a filter that is only begun asks who.
  await input.press('ArrowDown');
  await expect(panel.getByRole('option', { name: 'From…' })).toHaveAttribute('aria-selected', 'true');
  await input.press('Enter');
  await expect(input).toHaveValue('from:');
  await input.pressSequentially('jonas');
  await expect(panel.getByRole('option', { name: /Mail from Jonas Weber/ })).toBeVisible();
  await input.press('ArrowDown');
  await input.press('Enter');
  await expect(input).toHaveValue(/^from:jonas\S*@\S+ $/);
  await expect(panel).toHaveCount(0);
  await expect(input).toBeFocused();
  await expect(page.getByRole('status').filter({ hasText: /^\d+ conversations?$/ })).toBeVisible();

  // The filter can be taken out, which ends a search that had nothing else.
  await page.getByRole('button', { name: /^Remove filter: From jonas/ }).click();
  await expect(page.getByRole('listbox', { name: 'Inbox' })).toBeVisible();

  // It is kept, and forgotten on request.
  await input.click();
  const kept = panel.getByRole('option', { name: /^from:jonas/ });
  await expect(kept).toBeVisible();
  await kept.hover();
  await kept.getByTitle('Remove (Del)').click();
  await expect(kept).toHaveCount(0);
  await input.press('Escape');
  await expect(panel).toHaveCount(0);
});

test('found words are marked, and a search without results says what to try', async ({ page, app }) => {
  await page.goto(`${E2E_ENTRY}?scenario=demo&ready=1`);
  await app.ready();
  // The filters stay in reach while suggestions are open.
  await searchFor(page, 'invoice has:attachment');
  await expect(page.getByRole('option', { name: /^invoice-\d+/i }).first()).toBeVisible();
  await page.getByRole('button', { name: 'Remove filter: Has a file' }).click();
  await expect(page.getByRole('combobox', { name: 'Search' })).toHaveValue('invoice');
  await expect(page.locator('.sift-row mark').first()).toHaveText(/invoice/i);

  await searchFor(page, 'zeppelin is:unread');
  await expect(page.getByText('Nothing found for “zeppelin is:unread”')).toBeVisible();
  await page.getByRole('button', { name: 'Without “Unread”' }).click();
  await expect(page.getByText('Nothing found for “zeppelin”')).toBeVisible();
  await page.getByRole('button', { name: 'Search Gmail' }).click();
  await expect(page.getByText('Check the spelling, or try fewer words.')).toBeVisible();
});
