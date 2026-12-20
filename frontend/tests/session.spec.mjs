import { test, expect } from '@playwright/test';


test.beforeEach(async ({ page }) => {
  for (const resource of ['locations', 'devices']) {
    await page.route('**/api/v1/' + resource, route => route.fulfill({ json: [] }));
  }
});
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
  const refresh = page.getByRole('button', { name: 'Opnieuw proberen' });
  await expect(refresh).toBeDisabled();
  await refresh.click({ force: true });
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
  await page.getByRole('button', { name: 'Account' }).click();
  await page.getByRole('button', { name: 'Uitloggen' }).click();
  await expect(page.getByRole('heading', { name: 'Inloggen' })).toBeVisible();
  const finished = page.waitForResponse('**/api/v1/version');
  pending.resolve(undefined);
  await (await finished).finished();
  await expect(page.getByRole('heading', { name: 'Inloggen' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Serverstatus' })).toHaveCount(0);
});

test('na inloggen kan uitloggen al tijdens de statuscontrole', async ({ page }) => {
  await page.clock.install({ time: new Date('2030-01-01T00:00:00Z') });
  await page.clock.pauseAt(new Date('2030-01-01T00:00:01Z'));
  const version = Promise.withResolvers();
  const logout = Promise.withResolvers();
  await page.route('**/api/v1/auth/me', route =>
    route.fulfill({ json: { username: 'demo', role: 'viewer' } }));
  await page.route('**/api/v1/auth/me', route => route.fulfill({ status: 401 }), { times: 1 });
  await page.route('**/api/v1/auth/login', route => route.fulfill({ status: 204 }));
  await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
  await page.route('**/api/v1/version', async route => {
    await version.promise;
    await route.fulfill({ json: { version: '1' } });
  });
  await page.route('**/api/v1/auth/logout', async route => {
    await logout.promise;
    await route.fulfill({ status: 204 });
  });
  await page.goto('/');
  await page.getByLabel('Gebruikersnaam').fill('demo');
  await page.getByLabel('Wachtwoord', { exact: true }).fill('test');
  const requested = page.waitForRequest('**/api/v1/version');
  await page.getByRole('button', { name: 'Inloggen' }).click();
  await requested;
  await page.getByRole('button', { name: 'Account' }).click();
  await page.getByRole('button', { name: 'Uitloggen', exact: true }).click();
  const finished = page.waitForResponse('**/api/v1/version');
  version.resolve(undefined);
  await (await finished).finished();
  await expect(page.getByRole('button', { name: 'Bezig met uitloggen…' })).toBeDisabled();
  logout.resolve(undefined);
  await expect(page.getByRole('heading', { name: 'Inloggen' })).toBeVisible();
});

test('mislukt uitloggen herstelt een onderbroken statuscontrole', async ({ page }) => {
  let checks = 0;
  const pending = Promise.withResolvers();
  await page.route('**/api/v1/auth/me', route => {
    checks++;
    return route.fulfill({ json: { username: 'demo', role: 'viewer' } });
  });
  await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
  await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '2' } }));
  await page.route('**/api/v1/version', async route => {
    await pending.promise;
    await route.fulfill({ json: { version: '1' } });
  }, { times: 1 });
  await page.route('**/api/v1/auth/logout', route => route.fulfill({ status: 500 }));

  const requested = page.waitForRequest('**/api/v1/version');
  await page.goto('/');
  await requested;
  await page.getByRole('button', { name: 'Account' }).click();
  await page.getByRole('button', { name: 'Uitloggen' }).click();
  await expect(page.getByRole('alert')).toContainText('Uitloggen is mislukt');
  await expect(page.locator('.version')).toHaveText('2');
  expect(checks).toBe(2);

  const finished = page.waitForResponse('**/api/v1/version');
  pending.resolve(undefined);
  await (await finished).finished();
  await expect(page.locator('.version')).toHaveText('2');
  await expect(page.getByRole('button', { name: 'Status vernieuwen' })).toBeEnabled();
});

for (const status of [200, 401, 503]) {
  test(`verloren uitlogantwoord met volledige status controleert de sessie opnieuw (HTTP ${status})`, async ({ page }) => {
    const identity = { username: 'demo', role: 'viewer' };
    await page.route('**/api/v1/auth/me', route => route.fulfill({ json: identity }));
    await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
    await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
    await page.route('**/api/v1/auth/logout', route => route.abort());
    await page.goto('/');
    await expect(page.locator('.version')).toHaveText('1');

    const pending = Promise.withResolvers();
    await page.route('**/api/v1/auth/me', async route => {
      await pending.promise;
      await route.fulfill(status === 200 ? { json: identity } : { status });
    });
    await page.getByRole('button', { name: 'Account' }).click();
    await page.getByRole('button', { name: 'Uitloggen' }).click();
    try {
      await expect(page.getByRole('status')).toHaveText('Sessie controleren…');
      await expect(page.getByRole('heading', { name: 'Serverstatus' })).toHaveCount(0);
    } finally {
      pending.resolve(undefined);
    }

    if (status === 401) {
      await expect(page.getByRole('button', { name: 'Inloggen' })).toBeVisible();
    } else if (status === 200) {
      await expect(page.locator('.version')).toHaveText('1');
      await expect(page.getByRole('alert')).toContainText('Uitloggen is mislukt');
    } else {
      await expect(page.getByRole('heading', { name: 'Sessiecontrole mislukt' })).toBeVisible();
      await expect(page.getByRole('button', { name: 'Opnieuw proberen' })).toBeEnabled();
    }
  });
}

for (const width of [1280, 320]) {
  test(`dashboard herstelt de sessie en ondersteunt toetsenbordbediening bij ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    const restore = Promise.withResolvers();
    await page.route('**/api/v1/auth/me', async route => {
      await restore.promise;
      await route.fulfill({ json: { username: 'demo', role: 'viewer' } });
    });
    await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
    await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
    await page.goto('/');
    await expect(page.getByRole('status')).toHaveText('Sessie controleren…');
    await expect(page.getByRole('heading', { name: 'Dashboard' })).toHaveCount(0);
    restore.resolve(undefined);
    await expect(page.getByText('Nog geen inventaris beschikbaar')).toBeVisible();
    await expect(page.getByRole('button', { name: 'Locatie toevoegen' })).toHaveCount(0);

    const link = page.getByRole('link', { name: 'Dashboard' });
    if (width === 320) {
      const menu = page.getByRole('button', { name: 'Menu' });
      await expect(link).toBeHidden();
      await menu.press('Enter');
      await page.keyboard.press('Tab');
      await expect(link).toBeFocused();
      await page.keyboard.press('Escape');
      await expect(menu).toBeFocused();
      await menu.press('Space');
    }
    await expect(link).toHaveAttribute('aria-current', 'page');
    await link.press('Enter');
    await expect(page).toHaveURL(/\/$/);
    // Dashboard targets the current URL. Wait for navigation to reset focus.
    await expect(page.locator('body')).toBeFocused();
    const account = page.getByRole('button', { name: 'Account' });
    await account.press('Enter');
    await expect(account).toBeFocused();
    await expect(page.getByText('demo', { exact: true })).toBeVisible();
    await expect(page.getByText('Rol · viewer')).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await page.keyboard.press('Tab');
    await expect(page.getByRole('button', { name: 'Uitloggen' })).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(account).toBeFocused();
    await expect(page.getByRole('button', { name: 'Uitloggen' })).toBeHidden();

    await page.route('**/api/v1/auth/me', route => route.fulfill({ status: 401 }));
    await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
    await expect(page.getByRole('alert')).toHaveText('Je sessie is verlopen. Log opnieuw in.');
    await expect(account).toHaveCount(0);
  });
}

test('op mobiel kan de gebruiker een mislukte statuscontrole herhalen en uitloggen', async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 740 });
  await page.route('**/api/v1/auth/me', route =>
    route.fulfill({ json: { username: 'demo', role: 'viewer' } }));
  await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
  await page.route('**/health', route => route.fulfill({ status: 503 }), { times: 1 });
  await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
  await page.route('**/api/v1/auth/logout', route => route.fulfill({ status: 204 }));
  await page.goto('/');
  await expect(page.getByText('Controle mislukt', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Opnieuw proberen' }).click();
  await expect(page.getByText('Bereikbaar', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Account' }).click();
  await page.getByRole('button', { name: 'Uitloggen' }).click();
  await expect(page.getByRole('heading', { name: 'Inloggen' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Dashboard' })).toHaveCount(0);
});

test('Netwerken toont een mislukte uitlogpoging bij een actieve sessie', async ({ page }) => {
  await page.route('**/api/v1/auth/me', route =>
    route.fulfill({ json: { username: 'demo', role: 'viewer' } }));
  await page.route('**/api/v1/auth/logout', route => route.fulfill({ status: 500 }));
  await page.goto('/?pagina=netwerken');
  await page.getByRole('button', { name: 'Account' }).click();
  await page.getByRole('button', { name: 'Uitloggen' }).click();
  const alert = page.getByRole('alert').filter({ hasText: 'Uitloggen is mislukt' });
  await expect(alert).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Netwerken', exact: true })).toBeVisible();
});

test('inklapbare navigatie verplaatst focus van Netwerken naar Menu', async ({ page }) => {
  await page.setViewportSize({ width: 641, height: 800 });
  await page.route('**/api/v1/auth/me', route =>
    route.fulfill({ json: { username: 'demo', role: 'viewer' } }));
  await page.goto('/');
  await page.getByRole('link', { name: 'Dashboard' }).press('Tab');
  await expect(page.getByRole('link', { name: 'Netwerken' })).toBeFocused();
  await page.setViewportSize({ width: 320, height: 800 });
  await expect(page.getByRole('button', { name: 'Menu' })).toBeFocused();
});

for (const focus of ['Menu', 'Dashboard']) {
  test(`mobiele navigatie sluit bij verbreden met focus op ${focus}`, async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 800 });
    await page.route('**/api/v1/auth/me', route =>
      route.fulfill({ json: { username: 'demo', role: 'viewer' } }));
    await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
    await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
    await page.goto('/');

    const menu = page.getByRole('button', { name: 'Menu' });
    const dashboard = page.getByRole('link', { name: 'Dashboard' });
    await menu.press('Enter');
    if (focus === 'Dashboard') await page.keyboard.press('Tab');
    await expect(focus === 'Dashboard' ? dashboard : menu).toBeFocused();

    await page.setViewportSize({ width: 641, height: 800 });
    await expect(page.locator('button[aria-controls="navigation"]')).toHaveAttribute('aria-expanded', 'false');
    await expect(dashboard).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(dashboard).toBeFocused();

    await page.setViewportSize({ width: 320, height: 800 });
    await expect(menu).toBeVisible();
    await expect(dashboard).toBeHidden();
    await expect(menu).toBeFocused();

    await page.setViewportSize({ width: 641, height: 800 });
    await expect(dashboard).toBeFocused();
    await page.keyboard.press('Tab');
    await expect(page.getByRole('link', { name: 'Netwerken' })).toBeFocused();
    await page.keyboard.press('Tab');
    const account = page.getByRole('button', { name: 'Account' });
    await expect(account).toBeFocused();
    await page.setViewportSize({ width: 320, height: 800 });
    await expect(menu).toBeVisible();
    await expect(account).toBeFocused();
  });
}
