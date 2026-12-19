import { test, expect } from '@playwright/test';

for (const width of [320, 1280]) {
  test('apparaat toevoegen en verplaatsen bij ' + width + 'px', async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const locations = ['Studio', 'Werkplaats'].map((name, i) => ({ id: i + 1, name, notes: '', labels: '' }));
    /** @type {Array<import('../src/lib/api/index').Device>} */
    let devices = [];
    await page.route('**/api/v1/auth/me', route => route.fulfill({ json: { username: 'demo', role: 'admin' } }));
    await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
    await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '0.1.0' } }));
    await page.route('**/api/v1/locations', route => route.fulfill({ json: locations }));
    await page.route('**/api/v1/devices*', route => {
      if (route.request().method() === 'GET') return route.fulfill({ json: devices });
      devices = [{ ...route.request().postDataJSON(), id: 8 }];
      return route.fulfill({ json: devices[0] });
    });
    await page.route('**/api/v1/devices/8', route => {
      devices = [{ ...route.request().postDataJSON(), id: 8 }];
      return route.fulfill({ json: devices[0] });
    });
    await page.goto('/');
    await page.getByRole('button', { name: 'Apparaat toevoegen' }).click();
    await page.getByLabel('Naam', { exact: true }).fill('Archiefserver');
    await page.getByLabel('Hostnaam').fill('archief.lab');
    await page.getByLabel('IP-adres').fill('192.0.2.24');
    await page.getByLabel('Labels').fill('opslag, back-up');
    await page.getByRole('button', { name: 'Opslaan' }).click();
    const studio = page.getByRole('article').filter({ hasText: 'Studio' });
    await expect(studio.getByText('Archiefserver')).toBeVisible();
    await expect(studio.getByRole('button', { name: 'Locatie verwijderen' })).toHaveCount(0);
    await studio.getByRole('button', { name: 'Apparaat wijzigen' }).click();
    await page.getByRole('combobox', { name: 'Locatie' }).selectOption({ label: 'Werkplaats' });
    await page.getByRole('button', { name: 'Opslaan' }).click();
    await expect(page.getByRole('article').filter({ hasText: 'Werkplaats' }).getByText('Archiefserver')).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  });
}

test('locatie beheren na een mislukte laadpoging', async ({ page }) => {
  await page.route('**/api/v1/auth/me', route => route.fulfill({ json: { username: 'demo', role: 'admin' } }));
  await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
  await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
  await page.route('**/api/v1/devices', route => route.fulfill({ json: [] }));
  /** @type {Array<import('../src/lib/api/index').Location>} */
  let locations = [];
  await page.route('**/api/v1/locations', route => {
    if (route.request().method() === 'GET') return route.fulfill({ json: locations });
    locations = [{ ...route.request().postDataJSON(), id: 4 }];
    return route.fulfill({ status: 201, json: locations[0] });
  });
  await page.route('**/api/v1/locations', route => route.fulfill({ status: 503 }), { times: 1 });
  await page.route('**/api/v1/locations/4', route => {
    if (route.request().method() === 'DELETE') {
      locations = [];
      return route.fulfill({ status: 204 });
    }
    locations = [{ ...route.request().postDataJSON(), id: 4 }];
    return route.fulfill({ json: locations[0] });
  });
  await page.goto('/');
  await expect(page.getByRole('alert')).toContainText('503');
  await page.getByRole('button', { name: 'Inventaris opnieuw laden' }).click();
  await page.getByRole('button', { name: 'Locatie toevoegen' }).click();
  await page.getByLabel('Naam').fill('Studio');
  await page.getByRole('button', { name: 'Opslaan' }).click();
  await page.getByRole('button', { name: 'Locatie wijzigen' }).click();
  await page.getByLabel('Naam').fill('Kelder');
  await page.getByRole('button', { name: 'Opslaan' }).click();
  await expect(page.getByRole('heading', { name: 'Kelder' })).toBeVisible();
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: 'Locatie verwijderen' }).click();
  await expect(page.getByText('Nog geen inventaris beschikbaar')).toBeVisible();
});
