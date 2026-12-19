import { test, expect } from '@playwright/test';

for (const width of [320, 1280]) {
  test('apparaat toevoegen en verplaatsen bij ' + width + 'px', async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const locations = ['Lab', 'Lab'].map((name, i) => ({ revision: 1, id: i + 1, name, notes: '', labels: '' }));
    /** @type {Array<import('../src/lib/api/index').Device>} */
    let devices = [];
    await page.route('**/api/v1/auth/me', route => route.fulfill({ json: { username: 'demo', role: 'admin' } }));
    await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
    await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '0.1.0' } }));
    await page.route('**/api/v1/locations', route => route.fulfill({ json: locations }));
    await page.route('**/api/v1/devices*', route => {
      if (route.request().method() === 'GET') return route.fulfill({ json: devices });
      devices = [{ ...route.request().postDataJSON(), revision: 1, id: 8 }];
      return route.fulfill({ json: devices[0] });
    });
    await page.route('**/api/v1/devices/8', route => {
      devices = [{ ...route.request().postDataJSON(), revision: 1, id: 8 }];
      return route.fulfill({ json: devices[0] });
    });
    await page.goto('/');
    await page.getByRole('button', { name: 'Apparaat toevoegen' }).click();
    await page.getByLabel('Naam', { exact: true }).fill('Archiefserver');
    await page.getByLabel('Hostnaam').fill('archief.lab');
    await page.getByLabel('IP-adres').fill('192.0.2.24');
    await page.getByLabel('Labels').fill('opslag, back-up');
    await page.getByRole('button', { name: 'Opslaan' }).click();
    const source = page.getByRole('article').filter({ hasText: 'Lab (#1)' });
    await expect(source.getByText('Archiefserver')).toBeVisible();
    await expect(source.getByRole('button', { name: 'Locatie verwijderen' })).toHaveCount(0);
    await source.getByRole('button', { name: 'Apparaat wijzigen' }).click();
    await page.getByRole('combobox', { name: 'Locatie' }).selectOption({ label: 'Lab (#2)' });
    await page.getByRole('button', { name: 'Opslaan' }).click();
    await expect(page.getByRole('article').filter({ hasText: 'Lab (#2)' }).getByText('Archiefserver')).toBeVisible();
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
    locations = [{ ...route.request().postDataJSON(), revision: 1, id: 4 }];
    return route.fulfill({ status: 201, json: locations[0] });
  });
  await page.route('**/api/v1/locations', route => route.fulfill({ status: 503 }), { times: 1 });
  await page.route('**/api/v1/locations/4', route => {
    if (route.request().method() === 'DELETE') {
      locations = [];
      return route.fulfill({ status: 204 });
    }
    locations = [{ ...route.request().postDataJSON(), revision: 1, id: 4 }];
    return route.fulfill({ json: locations[0] });
  });
  await page.goto('/');
  await expect(page.getByRole('alert')).toContainText('503');
  await page.getByRole('button', { name: 'Inventaris opnieuw laden' }).click();
  await page.getByRole('button', { name: 'Locatie toevoegen' }).click();
  await page.getByLabel('Naam').fill('   ');
  await page.getByRole('button', { name: 'Opslaan' }).click();
  await expect(page.getByRole('alert')).toHaveText('Vul een geldige naam in.');
  expect(locations).toHaveLength(0);
  await page.getByLabel('Naam').fill('Studio');
  await page.getByRole('button', { name: 'Opslaan' }).click();
  await page.getByRole('button', { name: 'Locatie wijzigen' }).click();
  await page.getByLabel('Naam').fill('Kelder');
  await page.getByRole('button', { name: 'Opslaan' }).click();
  await expect(page.getByRole('heading', { name: 'Kelder' })).toBeVisible();
  await page.route('**/api/v1/locations/4', route => route.fulfill({ status: 409 }), { times: 1 });
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: 'Locatie verwijderen' }).click();
  await expect(page.getByRole('alert')).toContainText('apparaten op deze locatie');
  locations = [{ ...locations[0], name: 'Werkplaats' }];
  await page.getByRole('button', { name: 'Locatie wijzigen' }).click();
  await page.getByRole('button', { name: 'Annuleren' }).click();
  await expect(page.getByRole('heading', { name: 'Werkplaats' })).toBeVisible();
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: 'Locatie verwijderen' }).click();
  await expect(page.getByText('Nog geen inventaris beschikbaar')).toBeVisible();
});

for (const { editing, cancel } of [
  { editing: false, cancel: false }, { editing: true, cancel: false },
  { editing: false, cancel: true }, { editing: true, cancel: true }
]) {
  test('verdwenen bestemming bij apparaat ' + (editing ? 'wijzigen' : 'toevoegen') + (cancel ? ' en annuleren' : ' en vernieuwen'), async ({ page }) => {
    const original = { revision: 1, id: 1, name: 'Studio', labels: '', notes: '' };
    const destination = { ...original, id: 2, name: 'Kelder' };
    let locations = [original, destination];
    const device = { ...original, name: 'Archiefserver', location_id: 1, hostname: 'archief.lab', ip: '' };
    let devices = editing ? [device] : [];
    await page.route('**/api/v1/auth/me', route => route.fulfill({ json: { username: 'demo', role: 'admin' } }));
    await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
    await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
    await page.route('**/api/v1/locations', route => route.fulfill({ json: locations }));
    await page.route('**/api/v1/devices', route => route.fulfill({ json: devices }));
    const writePath = editing ? '**/api/v1/devices/1' : '**/api/v1/devices';
    await page.goto('/');
    await page.getByRole('button', { name: editing ? 'Apparaat wijzigen' : 'Apparaat toevoegen' }).click();
    await page.getByLabel('Naam', { exact: true }).fill('Archiefserver');
    await page.getByLabel('Hostnaam').fill('archief.lab');
    await page.getByLabel('Notities').fill('Rack 2');
    const selector = page.getByRole('combobox');
    await selector.selectOption({ label: 'Kelder' });
    locations = [original];
    await page.route(writePath, route => route.fulfill({ status: 409 }), { times: 1 });
    const save = page.getByRole('button', { name: 'Opslaan' });
    await save.click();
    await expect(page.getByRole('alert')).toContainText('De gekozen locatie bestaat niet meer');
    await expect(save).toBeDisabled();
    if (cancel) {
      await page.getByRole('button', { name: 'Annuleren' }).click();
      await expect(page.getByRole('heading', { name: 'Studio' })).toBeVisible();
      await expect(page.getByRole('heading', { name: 'Kelder' })).toHaveCount(0);
      await page.getByRole('button', { name: 'Apparaat toevoegen' }).click();
      await expect(selector.getByRole('option', { name: 'Studio' })).toHaveCount(1);
      await expect(selector.getByRole('option', { name: 'Kelder' })).toHaveCount(0);
      return;
    }
    await page.getByRole('button', { name: 'Locaties vernieuwen' }).click();
    await expect(selector.getByRole('option', { name: 'Kelder' })).toHaveCount(0);
    await selector.selectOption({ label: 'Studio' });
    await page.route(writePath, route => {
      devices = [{ ...route.request().postDataJSON(), revision: 1, id: 1 }];
      return route.fulfill({ json: devices[0] });
    }, { times: 1 });
    await save.click();
    await expect(page.getByRole('article').getByText('Rack 2')).toBeVisible();
    expect(devices[0]).toMatchObject({ name: 'Archiefserver', hostname: 'archief.lab', notes: 'Rack 2', location_id: 1 });
  });
}

for (const kind of ['locations', 'devices']) {
  for (const action of ['wijzigen', 'verwijderen']) {
    test(`verdwenen record bij ${kind} ${action}`, async ({ page }) => {
      const isDevice = kind === 'devices';
      const location = { revision: 1, id: 1, name: 'Studio', labels: '', notes: '' };
      const device = { ...location, name: 'Archiefserver', location_id: 1, hostname: 'archief.lab', ip: '' };
      let missing = false;
      await page.route('**/api/v1/auth/me', route => route.fulfill({ json: { username: 'demo', role: 'admin' } }));
      await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
      await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
      await page.route('**/api/v1/locations', route => route.fulfill({
        json: missing ? [{ ...location, id: 2, name: 'Werkplaats' }] : [location]
      }));
      await page.route('**/api/v1/devices', route => route.fulfill({ json: isDevice && !missing ? [device] : [] }));
      await page.route(`**/api/v1/${kind}/1`, route => {
        missing = true;
        return route.fulfill({ status: 404 });
      });
      await page.goto('/');
      const editing = action === 'wijzigen';
      if (!editing) page.once('dialog', dialog => dialog.accept());
      await page.getByRole('button', { name: (isDevice ? 'Apparaat ' : 'Locatie ') + action }).click();
      if (editing) {
        await page.getByLabel('Notities').fill('Rack 2');
        await page.getByRole('button', { name: 'Opslaan' }).click();
      }
      await expect(page.getByRole('alert')).toContainText(isDevice ? 'Dit apparaat bestaat niet meer' : 'Deze locatie bestaat niet meer');
      if (editing) {
        await expect(page.getByLabel('Notities')).toHaveValue('Rack 2');
        await expect(page.getByRole('button', { name: 'Opslaan' })).toBeDisabled();
        await page.getByRole('button', { name: 'Annuleren' }).click();
      } else {
        await expect(page.getByRole('article')).toHaveCount(0);
        await page.getByRole('button', { name: 'Inventaris opnieuw laden' }).click();
      }
      await expect(page.getByRole('heading', { name: 'Werkplaats' })).toBeVisible();
      await expect(page.getByRole('heading', { name: isDevice ? device.name : location.name })).toHaveCount(0);
    });
  }
}

test('onvolledige inventaris opnieuw laden na een verplaatsing', async ({ page }) => {
  const lab = { revision: 1, id: 1, name: 'Lab', notes: '', labels: '' };
  const destination = { ...lab, id: 2, name: 'Studio' };
  const device = { ...lab, name: 'Archiefserver', location_id: 2, hostname: 'archief.lab', ip: '' };
  await page.route('**/api/v1/auth/me', route => route.fulfill({ json: { username: 'demo', role: 'admin' } }));
  await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
  await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
  await page.route('**/api/v1/devices', route => route.fulfill({ json: [device] }));
  await page.route('**/api/v1/locations', route => route.fulfill({ json: [lab, destination] }));
  await page.route('**/api/v1/locations', route => route.fulfill({ json: [lab] }), { times: 1 });
  await page.goto('/');
  await expect(page.getByRole('alert')).toContainText('tijdens het laden gewijzigd');
  await expect(page.getByRole('article')).toHaveCount(0);
  await page.getByRole('button', { name: 'Inventaris opnieuw laden' }).click();
  await expect(page.getByRole('article').filter({ hasText: 'Studio' }).getByText('Archiefserver')).toBeVisible();
});

for (const kind of ['locations', 'devices']) {
  test('concept behouden na een gelijktijdige wijziging: ' + kind, async ({ page }) => {
    const lab = { id: 1, revision: 1, name: 'Lab', labels: '', notes: '' };
    const studio = { ...lab, id: 2, name: 'Studio' };
    let location = lab;
    let device = { ...lab, name: 'NAS', hostname: 'nas.lab', ip: '', location_id: 1 };
    const isDevice = kind === 'devices';
    await page.route('**/api/v1/auth/me', route => route.fulfill({ json: { username: 'demo', role: 'admin' } }));
    await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
    await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
    await page.route('**/api/v1/locations', route => route.fulfill({ json: [location, studio] }));
    await page.route('**/api/v1/devices', route => route.fulfill({ json: [device] }));
    await page.goto('/');
    await page.getByRole('button', { name: isDevice ? 'Apparaat wijzigen' : 'Locatie wijzigen' }).first().click();
    await page.getByLabel('Notities').fill('Rack 2');
    await page.route('**/api/v1/' + kind + '/1', route => {
      const draft = route.request().postDataJSON();
      if (draft.revision === 1) {
        location = { ...lab, revision: 2, name: 'Serverruimte' };
        device = { ...device, revision: 2, location_id: 2 };
        return route.fulfill({ status: 412 });
      }
      expect(draft.revision).toBe(2);
      expect(isDevice ? draft.location_id : draft.name).toBe(isDevice ? 2 : 'Serverruimte');
      if (isDevice) device = { ...draft, id: 1, revision: 3 };
      else location = { ...draft, id: 1, revision: 3 };
      return route.fulfill({ json: isDevice ? device : location });
    });
    const save = page.getByRole('button', { name: 'Opslaan' });
    await save.click();
    await expect(page.getByRole('alert')).toContainText('andere beheerder');
    await expect(save).toBeDisabled();
    await page.getByRole('button', { name: 'Gegevens vernieuwen' }).click();
    await expect(page.getByLabel('Notities')).toHaveValue('Rack 2');
    await save.click();
    await expect(page.getByText('Rack 2')).toBeVisible();
  });
}

for (const kind of ['locations', 'devices']) {
  test('aanmaak herhalen na verloren antwoord: ' + kind, async ({ page }) => {
    const lab = { id: 1, revision: 1, name: 'Lab', labels: '', notes: '' };
    const isDevice = kind === 'devices';
    /** @type {string[]} */
    const keys = [];
    await page.route('**/api/v1/auth/me', route => route.fulfill({ json: { username: 'demo', role: 'admin' } }));
    await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
    await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
    await page.route('**/api/v1/locations', route => route.fulfill({ json: [lab] }));
    await page.route('**/api/v1/devices', route => route.fulfill({ json: [] }));
    await page.route('**/api/v1/' + kind, route => {
      if (route.request().method() === 'GET') return route.fallback();
      const draft = route.request().postDataJSON();
      keys.push(draft.request_id);
      // The server received the creation, but its response never reaches the form.
      if (keys.length === 1) return;
      return route.fulfill({ status: 201, json: { ...draft, id: 2, revision: 1 } });
    });
    await page.goto('/');
    const add = page.getByRole('button', { name: isDevice ? 'Apparaat toevoegen' : 'Locatie toevoegen' });
    const save = page.getByRole('button', { name: 'Opslaan' });
    for (let attempt = 0; attempt < 2; attempt++) {
      await add.click();
      await page.getByLabel('Naam', { exact: true }).fill('Archief');
      if (isDevice) await page.getByLabel('Hostnaam').fill('archief.lab');
      await save.click();
      if (!attempt) {
        await expect(page.getByRole('alert')).toContainText('niet binnen de tijd', { timeout: 10000 });
        await save.click();
      }
      await expect(add).toBeVisible();
    }
    expect(keys[0]).toMatch(/^[a-f0-9]{32}$/);
    expect(keys[1]).toBe(keys[0]);
    expect(keys[2]).not.toBe(keys[0]);
  });
}
