import { test, expect } from '@playwright/test';

test('achtergrondcontroles behouden een lopende statusvernieuwing', async ({ page }) => {
  await page.clock.install();
  const pending = Promise.withResolvers();
  let checks = 0;
  let health = 0;
  let version = 0;
  await page.route('**/api/v1/auth/me', async route => {
    if (++checks === 2) await pending.promise;
    await route.fulfill({ json: { username: 'demo', role: 'viewer' } });
  });
  await page.route('**/health', route => {
    health++;
    return route.fulfill({ json: { status: 'ok' } });
  });
  await page.route('**/api/v1/version', route =>
    route.fulfill({ json: { version: String(++version) } }));
  await page.goto('/');
  await expect(page.locator('.version')).toHaveText('1');
  // Reach the polling boundary while the manual /me is still within its timeout.
  await page.clock.fastForward(29000);
  await page.getByRole('button', { name: 'Status vernieuwen' }).click();
  await expect.poll(() => checks).toBe(2);
  await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
  await page.clock.fastForward(1000);
  pending.resolve(undefined);
  await expect(page.locator('.version')).toHaveText('2');
  expect(checks).toBe(2);
  expect(health).toBe(2);
});

test('alleen een onbevestigde login geeft cookieadvies', async ({ page }) => {
  await page.route('**/api/v1/auth/me', route => route.fulfill({ status: 401 }));
  await page.route('**/api/v1/auth/login', route => route.fulfill({ status: 204 }));
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'Inloggen' })).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);
  await page.getByLabel('Gebruikersnaam').fill('demo');
  await page.getByLabel('Wachtwoord', { exact: true }).fill('test');
  await page.getByRole('button', { name: 'Inloggen' }).click();
  await expect(page.getByRole('alert')).toContainText('Controleer of cookies zijn ingeschakeld');
});

test('uitloggen tijdens het ophalen van de versie houdt de status verborgen', async ({ page }) => {
  const pending = Promise.withResolvers();
  await page.route('**/api/v1/auth/me', route =>
    route.fulfill({ json: { username: 'demo', role: 'viewer' } }));
  await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
  await page.route('**/api/v1/version', async route => {
    await pending.promise;
    await route.fulfill({ json: { version: '1' } });
  });
  await page.route('**/api/v1/auth/logout', route => route.fulfill({ status: 204 }));
  const requested = page.waitForRequest('**/api/v1/version');
  await page.goto('/');
  await requested;
  await page.getByRole('button', { name: 'Uitloggen' }).click();
  await expect(page.getByRole('heading', { name: 'Inloggen' })).toBeVisible();
  const finished = page.waitForResponse('**/api/v1/version');
  pending.resolve(undefined);
  await (await finished).finished();
  await expect(page.getByRole('heading', { name: 'Inloggen' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Serverstatus' })).toHaveCount(0);
});
