const { test, expect } = require('@playwright/test');

const site = 'http://127.0.0.1:18737';
const sh = 'http://127.0.0.1:18738';

test.beforeEach(async ({ page }) => {
  await page.route('**/*', route => {
    const origin = new URL(route.request().url()).origin;
    return [site, sh].includes(origin) ? route.continue() : route.abort();
  });
});

test('the author sees their pending entry after reload', async ({ page }) => {
  await page.goto(site);
  await page.locator('#guestbook summary').click();
  await page.getByLabel('message').fill('Browser test');
  await page.locator('#gb-form button[type=submit]').click();
  await expect(page.locator('#gb-status')).toContainText('sent!');
  await page.reload();
  await expect(page.locator('#gb-list')).toContainText('Browser test');
  const publicEntries = await page.request.get(site + '/api/guestbook');
  expect(await publicEntries.json()).toEqual([]);
});

test('site pages load local scripts and styles', async ({ page }) => {
  for (const path of ['/', '/tools.html']) {
    const response = await page.goto(site + path);
    expect(response.status()).toBe(200);
    await expect(page).toHaveTitle(/kurumi\.world/);
    await expect(page.locator("main")).toBeVisible();
    for (const src of await page.locator('script[src], link[rel=stylesheet]').evaluateAll(
      nodes => nodes.map(n => n.src || n.href))) {
      if (new URL(src).origin === site) expect((await page.request.get(src)).status()).toBe(200);
    }
  }
});

test('sh opens and closes its login form', async ({ page }) => {
  await page.route(sh + '/api/me', route => route.fulfill({ json: { username: null } }));
  await page.route(sh + '/api/space', route => route.fulfill({ json: {} }));
  await page.goto(sh);
  expect(await page.evaluate(() => document.styleSheets.length)).toBeGreaterThan(0);
  await page.locator('#sh-show-login').click();
  await expect(page.locator('#sh-auth-user')).toBeFocused();
  await page.locator('#sh-auth-cancel').click();
  await expect(page.locator('#sh-auth-form')).toBeHidden();
});
