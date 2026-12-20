import { test, expect } from '@playwright/test';

for (const width of [320, 1280]) {
  test('apparaat toevoegen en verplaatsen bij ' + width + 'px', async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const locations = ['Lab', 'Lab', 'Lab (#1)'].map((name, i) => ({ revision: 1, id: i + 1, name, notes: '', labels: '' }));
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
    const source = page.getByRole('article').filter({ hasText: '#1 — Lab' });
    await expect(source.getByText('Archiefserver')).toBeVisible();
    await expect(source.getByRole('button', { name: 'Locatie verwijderen' })).toHaveCount(0);
    await source.getByRole('button', { name: 'Apparaat wijzigen' }).click();
    await page.getByRole('combobox', { name: 'Locatie' }).selectOption({ label: '#3 — Lab (#1)' });
    await page.getByRole('button', { name: 'Opslaan' }).click();
    await expect(page.getByRole('article').filter({ hasText: '#3 — Lab (#1)' }).getByText('Archiefserver')).toBeVisible();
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
  await page.route('**/api/v1/locations/4*', route => {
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
  await page.route('**/api/v1/locations/4*', route => route.fulfill({ status: 409 }), { times: 1 });
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: 'Locatie verwijderen' }).click();
  await expect(page.getByRole('alert')).toContainText('apparaten op deze locatie');
  locations = [{ ...locations[0], name: 'Werkplaats' }];
  await page.getByRole('button', { name: 'Locatie wijzigen' }).click();
  await page.getByRole('button', { name: 'Annuleren' }).click();
  await expect(page.getByRole('heading', { name: 'Werkplaats' })).toBeVisible();
  locations = [{ ...locations[0], revision: 2, name: 'Atelier' }];
  await page.route('**/locations/4?revision=1', route => route.fulfill({ status: 412 }), { times: 1 });
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: 'Locatie verwijderen' }).click();
  await expect(page.getByRole('alert')).toContainText('bevestig het verwijderen opnieuw');
  await expect(page.getByRole('heading', { name: '#4 — Atelier' })).toBeVisible();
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
    await selector.selectOption({ label: '#2 — Kelder' });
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
    await selector.selectOption({ label: '#1 — Studio' });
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
      await page.route(`**/api/v1/${kind}/1*`, route => {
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
  test('inventaris herstellen na verloren aanmaak- en verwijderantwoord: ' + kind, async ({ page }) => {
    const device = kind === 'devices';
    const item = device ? 'Apparaat' : 'Locatie';
    const lab = { id: 1, revision: 1, name: 'Lab', labels: '', notes: '' };
    /** @type {Array<import('../src/lib/api/index').Location>} */
    let rows = [];
    let posts = 0;
    let failRefresh = false;
    await page.route('**/api/v1/auth/me', route => route.fulfill({ json: { username: 'demo', role: 'admin' } }));
    await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
    await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
    await page.route('**/api/v1/' + (device ? 'locations' : 'devices'), route => route.fulfill({ json: device ? [lab] : [] }));
    await page.route('**/api/v1/' + kind, route => {
      if (route.request().method() === 'GET') {
        if (failRefresh) {
          failRefresh = false;
          return route.fulfill({ status: 503 });
        }
        return route.fulfill({ json: rows });
      }
      posts++;
      if (posts === 1) {
        failRefresh = true;
        return route.abort();
      }
      rows = [{ ...route.request().postDataJSON(), id: 2, revision: 1 }];
      return route.abort();
    });
    await page.goto('/');
    await page.getByRole('button', { name: item + ' toevoegen' }).click();
    await page.getByLabel('Naam', { exact: true }).fill('Archief');
    if (device) await page.getByLabel('Hostnaam').fill('archief.lab');
    const save = page.getByRole('button', { name: 'Opslaan' });
    await page.getByLabel('Labels (kommagescheiden)').fill('opslag');
    await page.getByLabel('Notities').fill('Tweede verdieping');
    if (device) await page.getByLabel('IP-adres').fill('192.0.2.9');
    await save.click();
    const reload = page.getByRole('button', { name: 'Inventaris opnieuw laden' });
    await expect(page.getByRole('alert')).toContainText('503');
    await reload.click();
    const restart = page.getByRole('button', { name: /nieuwe aanmaak starten/ });
    await expect(restart).toBeVisible();
    await expect(save).toHaveCount(0);
    await expect(page.getByRole('heading', { name: /Archief/ })).toHaveCount(0);
    await restart.click();
    await expect(page.getByLabel('Naam', { exact: true })).toHaveValue('Archief');
    await expect(page.getByLabel('Labels (kommagescheiden)')).toHaveValue('opslag');
    await expect(page.getByLabel('Notities')).toHaveValue('Tweede verdieping');
    if (device) {
      await expect(page.getByLabel('Hostnaam')).toHaveValue('archief.lab');
      await expect(page.getByLabel('IP-adres')).toHaveValue('192.0.2.9');
      await expect(page.getByRole('combobox', { name: 'Locatie' })).toHaveValue('1');
    }
    expect(posts).toBe(1);
    await save.click();
    await expect(page.getByRole('heading', { name: 'Archief' })).toBeVisible();
    await expect(save).toHaveCount(0);
    await page.getByRole('button', { name: 'Controle afgerond' }).click();
    expect(posts).toBe(2);

    await page.route('**/api/v1/' + kind + '/2*', route => {
      rows = [];
      return route.abort();
    });
    await page.getByRole('button', { name: item + ' wijzigen' }).click();
    await page.getByLabel('Notities').fill('Rack 2');
    await page.route('**/api/v1/' + kind + '/2*', route => {
      rows = [{ ...route.request().postDataJSON(), id: 2, revision: 2 }];
      return route.abort();
    }, { times: 1 });
    await save.click();
    await expect(page.getByRole('button', { name: 'Gegevens vernieuwen' })).toBeVisible();
    await page.getByRole('button', { name: 'Annuleren' }).click();
    await expect(page.getByText('Rack 2')).toBeVisible();

    page.once('dialog', dialog => dialog.accept());
    await page.getByRole('button', { name: item + ' verwijderen' }).click();
    await expect(reload).toBeVisible();
    await expect(page.getByRole('button', { name: /wijzigen|verwijderen/ })).toHaveCount(0);
    await reload.click();
    await expect(page.getByText(device ? 'Nog geen apparaten op deze locatie.' : 'Nog geen inventaris beschikbaar')).toBeVisible();
  });
}

test('rolwijziging tijdens aanmaken wacht op de uitkomst en ververst de inventaris', async ({ page }) => {
  let role = 'admin';
  const location = { id: 1, revision: 1, name: 'Werkplaats', labels: '', notes: '' };
  let committed = false;
  await page.route('**/api/v1/auth/me', route => route.fulfill({ json: { username: 'demo', role } }));
  await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
  await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
  await page.route('**/api/v1/devices', route => route.fulfill({ json: [] }));
  await page.route('**/api/v1/locations', route => route.fulfill({ json: committed ? [location] : [] }));
  await page.goto('/');
  await page.getByRole('button', { name: 'Locatie toevoegen' }).click();
  await page.getByLabel('Naam').fill(location.name);
  const pending = page.waitForRequest(request => request.method() === 'POST');
  const held = Promise.withResolvers();
  await page.route('**/api/v1/locations', async route => {
    await held.promise;
    committed = true;
    await route.abort();
  }, { times: 1 });
  await page.getByRole('button', { name: 'Opslaan' }).click();
  await pending;
  role = 'viewer';
  await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
  await expect(page.getByText('Inventaris laden…')).toBeVisible();
  held.resolve(undefined);
  await expect(page.getByRole('heading', { name: location.name })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Locatie wijzigen' })).toHaveCount(0);
});

/** @param {import('@playwright/test').Page} page */
async function mockServiceInventory(page) {
  const location = { id: 1, revision: 1, name: 'Lab', labels: '', notes: '' };
  const devices = ['Atlas', 'Nova'].map((name, i) => ({
    ...location, id: i + 1, location_id: 1, name, hostname: name.toLowerCase(), ip: ''
  }));
  const user = { username: 'demo', role: 'admin' };
  /** @type {Array<import('../src/lib/api/index').Service>} */
  const services = [];
  await page.route('**/api/v1/auth/me', route => route.fulfill({ json: user }));
  await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
  await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
  await page.route('**/api/v1/locations', route => route.fulfill({ json: [location] }));
  await page.route('**/api/v1/devices', route => route.fulfill({ json: devices }));
  await page.route('**/devices/*/services', route => {
    const device_id = Number(route.request().url().split('/').at(-2));
    if (route.request().method() === 'GET') return route.fulfill({ json: services.filter(s => s.device_id === device_id) });
    const row = { ...route.request().postDataJSON(), revision: 1, device_id, id: services.length + 1 };
    services.push(row);
    return route.fulfill({ status: 201, json: row });
  });
  return { user, services, devices };
}

test('services blijven na herladen bij het gekozen apparaat op mobiel', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 900 });
  const { user } = await mockServiceInventory(page);
  await page.goto('/');
  const nova = page.getByRole('region', { name: 'Services van Nova' });
  await page.route('**/devices/2/services', route => route.fulfill({ status: 503 }), { times: 1 });
  await nova.getByText('Services tonen').click();
  await expect(nova.getByRole('alert')).toContainText('503');
  await nova.getByText('Services opnieuw laden').click();
  await nova.getByText('Service toevoegen').click();
  await expect(nova.getByRole('group')).toHaveAccessibleName('Service toevoegen aan Nova (#2)');
  await nova.getByLabel('Naam').fill('Back-up');
  await nova.getByLabel('Installatietype').selectOption('docker_compose');
  await nova.getByLabel('Beschrijving').fill('Nachtelijke kopie');
  const held = Promise.withResolvers();
  await page.route('**/devices/2/services', async route => {
    await held.promise;
    await route.fulfill({ status: 422 });
  }, { times: 1 });
  const pending = page.waitForRequest(request => request.method() === 'POST');
  await nova.locator('form').evaluate(form => {
    if (!(form instanceof HTMLFormElement)) throw new Error('Serviceformulier ontbreekt.');
    form.requestSubmit();
    form.requestSubmit();
  });
  await pending;
  await expect(nova.getByText('Opslaan')).toBeDisabled();
  const edit = page.getByRole('button', { name: 'Apparaat wijzigen' }).last();
  await expect(edit).toBeDisabled();
  await expect(page.getByText('Locatie toevoegen')).toBeDisabled();
  await expect(page.getByText('Apparaat verwijderen').first()).toBeDisabled();
  held.resolve(undefined);
  await expect(nova.getByRole('alert')).toContainText('Controleer');
  await expect(nova.getByLabel('Naam')).toHaveValue('Back-up');
  await expect(nova.getByLabel('Installatietype')).toHaveValue('docker_compose');
  await expect(nova.getByLabel('Beschrijving')).toHaveValue('Nachtelijke kopie');
  await expect(edit).toBeEnabled();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
  await nova.getByText('Opslaan').click();
  await expect(nova.getByRole('listitem')).toContainText('Back-up');
  user.role = 'viewer';
  await page.reload();
  const atlas = page.getByRole('region', { name: 'Services van Atlas' });
  await nova.getByText('Services tonen').click();
  await atlas.getByText('Services tonen').click();
  await expect(atlas.getByText('Nog geen services op dit apparaat.')).toBeVisible();
  await expect(nova.getByRole('listitem')).toContainText('Back-up · Docker Compose');
  await expect(nova.getByText('Nachtelijke kopie')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Service toevoegen' })).toHaveCount(0);
});

for (const committed of [true, false]) {
  test('onbevestigde service beoordelen, opgeslagen: ' + committed, async ({ page }) => {
    const { services } = await mockServiceInventory(page);
    services.push({ id: 1, revision: 1, device_id: 2, name: 'Back-up', installation_type: 'systemd', description: null });
    await page.goto('/');
    const nova = page.getByRole('region', { name: 'Services van Nova' });
    await nova.getByText('Services tonen').click();
    await nova.getByText('Service toevoegen').click();
    await nova.getByLabel('Naam').fill(committed ? '\u0085Back-up' : 'Back-up');
    await page.route('**/devices/2/services', route => route.fulfill({ status: 503 }), { times: 1 });
    await page.route('**/devices/2/services', route => {
      if (committed) services.push({ ...route.request().postDataJSON(), name: 'Back-up', revision: 1, device_id: 2, id: 2 });
      return route.abort();
    }, { times: 1 });
    await nova.getByLabel('Naam').press('Enter');
    await expect(nova.getByText('Services opnieuw laden')).toBeVisible();
    await expect(nova.getByRole('button', { name: /concept opnieuw openen|Opslaan/ })).toHaveCount(0);
    await nova.getByText('Services opnieuw laden').click();
    await expect(nova.getByText('Opslaan is niet bevestigd.', { exact: false })).toBeVisible();
    await expect(nova.locator('form')).toHaveCount(0);
    if (committed) {
      await expect(nova.getByRole('listitem')).toHaveCount(2);
      await expect(nova.getByRole('status').filter({ hasText: 'Nieuw in de lijst' })).toContainText('“Back-up”: #2.');
      await nova.getByText('Controle afgerond').click();
      await expect(nova.getByText('Service toevoegen')).toBeVisible();
    } else {
      await expect(nova.getByRole('listitem')).toContainText('Back-up');
      await expect(nova.getByText('Geen nieuwe service met dezelfde gegevens als “Back-up” gevonden.')).toBeVisible();
      await nova.getByText('Service ontbreekt — concept opnieuw openen').click();
      await expect(nova.getByLabel('Naam')).toHaveValue('Back-up');
      await nova.getByLabel('Naam').press('Enter');
      await expect(nova.getByRole('listitem')).toHaveCount(2);
    }
    expect(services).toHaveLength(2);
  });
}

test('inventaris wacht op alle serviceaanvragen en de lijstverversing', async ({ page }) => {
  await mockServiceInventory(page);
  await page.goto('/');
  const atlas = page.getByRole('region', { name: 'Services van Atlas' });
  const nova = page.getByRole('region', { name: 'Services van Nova' });
  for (const region of [atlas, nova]) {
    await region.getByText('Services tonen').click();
    await region.getByText('Service toevoegen').click();
    await region.getByLabel('Naam').fill('Monitor');
  }
  const refresh = Promise.withResolvers();
  await page.route('**/devices/1/services', async route => {
    if (route.request().method() === 'GET') await refresh.promise;
    await route.fallback();
  });
  const post = Promise.withResolvers();
  await page.route('**/devices/2/services', async route => {
    await post.promise;
    await route.fulfill({ status: 409 });
  }, { times: 1 });
  await atlas.getByText('Opslaan').click();
  await expect(atlas.getByText('Services laden…')).toBeVisible();
  await nova.getByText('Opslaan').click();
  post.resolve(undefined);
  const refreshInventory = nova.getByRole('button', { name: 'Concept sluiten en inventaris vernieuwen' });
  await expect(refreshInventory).toBeDisabled();
  const edit = page.getByRole('button', { name: 'Locatie wijzigen' });
  await expect(edit).toBeDisabled();
  refresh.resolve(undefined);
  await expect(atlas.getByRole('listitem')).toContainText('Monitor');
  await expect(edit).toBeEnabled();
  await expect(refreshInventory).toBeEnabled();
});

for (const missingOn of ['GET', 'POST']) {
  test('inventaris vernieuwen na verwijderd apparaat bij ' + missingOn, async ({ page }) => {
    const { devices } = await mockServiceInventory(page);
    await page.goto('/');
    const nova = page.getByRole('region', { name: 'Services van Nova' });
    const atlas = page.getByRole('region', { name: 'Services van Atlas' });
    await atlas.getByText('Services tonen').click();
    await atlas.getByText('Service toevoegen').click();
    await atlas.getByLabel('Naam').fill('Back-up');
    await atlas.getByLabel('Installatietype').selectOption('docker_compose');
    await atlas.getByLabel('Beschrijving').fill('Nachtelijke kopie');
    await page.route('**/devices/1/services', route => route.fulfill({ status: 422 }), { times: 1 });
    await atlas.getByText('Opslaan').click();
    await expect(atlas.getByRole('alert')).toContainText('Controleer de naam');
    let requests = 0;
    await page.route('**/devices/2/services', route => {
      if (route.request().method() !== missingOn) return route.fallback();
      requests++;
      return route.fulfill({ status: missingOn === 'GET' ? 404 : 409 });
    });
    await nova.getByText('Services tonen').click();
    if (missingOn === 'POST') {
      await nova.getByText('Service toevoegen').click();
      await nova.getByLabel('Naam').fill('Monitor');
      await nova.getByLabel('Installatietype').selectOption('docker_compose');
      await nova.getByLabel('Beschrijving').fill('Concept');
      await nova.getByText('Opslaan').click();
      await expect(nova.getByText('Opslaan')).toBeDisabled();
      await nova.locator('form').dispatchEvent('submit');
    }
    await expect(nova.getByRole('alert')).toContainText('bestaat niet meer');
    await nova.getByText('Services verbergen').click();
    await nova.getByText('Services tonen').click();
    if (missingOn === 'POST') {
      await expect(nova.getByLabel('Naam')).toHaveValue('Monitor');
      await expect(nova.getByLabel('Installatietype')).toHaveValue('docker_compose');
      await expect(nova.getByLabel('Beschrijving')).toHaveValue('Concept');
    }
    devices.splice(1, 1);
    await nova.getByRole('button', { name: /inventaris vernieuwen/i }).click();
    await atlas.getByText('Services tonen').click();
    await expect(nova).toHaveCount(0);
    await expect(atlas.getByLabel('Naam')).toHaveValue('Back-up');
    await expect(atlas.getByLabel('Installatietype')).toHaveValue('docker_compose');
    await expect(atlas.getByLabel('Beschrijving')).toHaveValue('Nachtelijke kopie');
    await expect(atlas.getByRole('alert')).toContainText('Controleer de naam');
    expect(requests).toBe(1);
  });
}

test('service accepteert aanvullende Unicode-tekens op beide lengtegrenzen', async ({ page }) => {
  const { services } = await mockServiceInventory(page);
  await page.goto('/');
  const nova = page.getByRole('region', { name: 'Services van Nova' });
  await nova.getByText('Services tonen').click();
  await nova.getByText('Service toevoegen').click();
  const name = 'a'.repeat(119) + '🧪';
  const description = 'b'.repeat(1999) + '🧪';
  await nova.getByLabel('Naam').fill(name);
  await nova.getByLabel('Beschrijving').fill(description);
  await nova.getByText('Opslaan').click();
  await expect(nova.getByRole('listitem')).toBeVisible();
  expect(services[0]).toMatchObject({ name, description });
});

test('serviceregistratie corrigeren, annuleren en bevestigd verwijderen', async ({ page }) => {
  const { services } = await mockServiceInventory(page);
  services.push(
    { id: 1, revision: 1, device_id: 1, name: 'Monitor', installation_type: 'other', description: 'Oud' },
    { id: 2, revision: 1, device_id: 1, name: 'Back-up', installation_type: 'systemd', description: null }
  );
  await page.route('**/devices/1/services/1?revision=*', route => {
    expect(new URL(route.request().url()).searchParams.get('revision')).toBe(String(services[0].revision));
    if (route.request().method() === 'PUT') {
      Object.assign(services[0], route.request().postDataJSON());
      services[0].revision++;
      return route.fulfill({ json: services[0] });
    }
    expect(route.request().method()).toBe('DELETE');
    services.shift();
    return route.fulfill({ status: 204 });
  });
  await page.goto('/');
  const atlas = page.getByRole('region', { name: 'Services van Atlas' });
  await atlas.getByText('Services tonen').click();
  const monitor = atlas.getByRole('listitem').filter({ hasText: 'Monitor' });
  await monitor.getByText('Service wijzigen').click();
  await expect(atlas.getByLabel('Naam')).toHaveValue('Monitor');
  await expect(atlas.getByLabel('Installatietype')).toHaveValue('other');
  await expect(atlas.getByLabel('Beschrijving')).toHaveValue('Oud');
  await atlas.getByLabel('Naam').fill('Concept');
  await atlas.getByText('Annuleren').click();
  await monitor.getByText('Service wijzigen').click();
  await expect(atlas.getByLabel('Naam')).toHaveValue('Monitor');
  await atlas.getByLabel('Naam').fill('Bewaking');
  await atlas.getByLabel('Installatietype').selectOption({ label: 'LXC' });
  await page.route('**/devices/1/services/1?revision=1', route => route.fulfill({ status: 422 }), { times: 1 });
  await atlas.getByText('Opslaan').click();
  await expect(atlas.getByRole('alert')).toBeVisible();
  await expect(monitor).toBeVisible();
  await atlas.getByText('Opslaan').click();
  const updated = atlas.getByRole('listitem').filter({ hasText: 'Bewaking' });
  await expect(updated).toContainText('Bewaking · LXC');
  await page.reload();
  await atlas.getByText('Services tonen').click();
  await expect(updated).toContainText('Bewaking · LXC');
  // A second administrator renames the registration after the list was loaded.
  Object.assign(services[0], { name: 'Nieuwe bewaking', revision: 3 });
  await page.route('**/devices/1/services/1?revision=2', route => route.fulfill({ status: 412 }), { times: 1 });
  let displayed = updated;
  for (const [confirmed, name] of [[false, 'Bewaking'], [true, 'Bewaking'], [true, 'Nieuwe bewaking']]) {
    page.once('dialog', async dialog => {
      expect(dialog.message()).toContain(name);
      expect(dialog.message()).toContain('Atlas');
      if (confirmed) await dialog.accept();
      else await dialog.dismiss();
    });
    await displayed.getByText('Registratie verwijderen').click();
    if (confirmed && name === 'Bewaking') {
      await expect(atlas.getByRole('alert')).toContainText('registratie is gewijzigd');
      displayed = atlas.getByRole('listitem').filter({ hasText: 'Nieuwe bewaking' });
      await expect(displayed).toBeVisible();
    }
  }
  await expect(displayed).toHaveCount(0);
  await page.reload();
  await atlas.getByText('Services tonen').click();
  await expect(atlas.getByRole('listitem')).toHaveCount(1);
  await expect(atlas.getByRole('listitem')).toContainText('Back-up');
});

for (const description of ['  Rack 2  ', '', null]) {
  test(`alleen installatietype wijzigen behoudt originele velden (${JSON.stringify(description)})`, async ({ page }) => {
    const { services } = await mockServiceInventory(page);
    const name = '\uFEFFMonitor';
    services.push({ id: 1, revision: 4, device_id: 1, name, installation_type: 'other', description });
    await page.route('**/devices/1/services/1?revision=4', route => {
      expect(route.request().postDataJSON()).toEqual({ name, installation_type: 'systemd', description });
      return route.fulfill({ status: 412 });
    });
    await page.goto('/');
    const atlas = page.getByRole('region', { name: 'Services van Atlas' });
    await atlas.getByText('Services tonen').click();
    await atlas.getByText('Service wijzigen').click();
    services[0].revision++;
    await atlas.getByLabel('Installatietype').selectOption('systemd');
    for (let attempt = 0; attempt < 2; attempt++) {
      await atlas.getByText('Opslaan').click();
      await expect(atlas.getByRole('alert')).toContainText('registratie is gewijzigd');
      await expect(atlas.getByText('Opslaan')).toBeEnabled();
    }
  });
}
