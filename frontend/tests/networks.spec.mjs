import { expect, test } from '@playwright/test';

const location = { id: 2, revision: 1, name: 'Lab', labels: '', notes: '' };
const subnet = { id: 3, revision: 1, location_id: 2, name: 'Opslag', cidr: '10.0.0.0/24', vlan_id: 30, gateway: '10.0.0.1' };

/** @param {import("@playwright/test").Page} page @param {string} role */
async function session(page, role) {
  await page.route('**/api/v1/auth/me', route => route.fulfill({ json: { username: 'demo', role } }));
  await page.route('**/api/v1/locations', route => route.fulfill({ json: [location] }));
  await page.route('**/api/v1/devices', route => route.fulfill({ json: [] }));
  await page.route('**/health', route => route.fulfill({ json: { status: 'ok' } }));
  await page.route('**/api/v1/version', route => route.fulfill({ json: { version: '1' } }));
}

test('subnet registreren, corrigeren en na bevestiging verwijderen', async ({ page }) => {
  await session(page, 'admin');
  /** @type {(typeof subnet)[]} */
  let rows = [];
  let linked = true;
  await page.route('**/api/v1/locations/2/subnets**', async route => {
    const req = route.request();
    if (req.method() === 'GET') return route.fulfill({ json: rows });
    expect(req.headers()['x-labpilot-csrf']).toBe('1');
    if (req.method() === 'POST') {
      const input = req.postDataJSON();
      if (input.cidr !== subnet.cidr) return route.fulfill({ status: 422 });
      expect(input).toEqual({ name: 'Opslag', cidr: subnet.cidr, vlan_id: 30, gateway: subnet.gateway });
      rows = [{ ...subnet, ...input }];
      return route.fulfill({ status: 201, json: rows[0] });
    }
    expect(req.url()).toContain('/subnets/3?revision=' + rows[0].revision);
    if (req.method() === 'PUT') {
      rows = [{ ...rows[0], ...req.postDataJSON(), revision: 2 }];
      return route.fulfill({ json: rows[0] });
    }
    expect(req.method()).toBe('DELETE');
    if (linked) return route.fulfill({ status: 409 });
    rows = [];
    return route.fulfill({ status: 204 });
  });
  await page.goto('/');
  await page.getByRole('link', { name: 'Netwerken' }).click();
  /** @param {string} name */
  const button = name => page.getByRole('button', { name, exact: true });
  await button('Subnet toevoegen').click();
  await page.getByLabel('Naam').fill('Opslag');
  await page.getByLabel('CIDR').fill('ongeldig');
  await page.getByLabel('VLAN-ID').fill('30');
  await page.getByLabel('Gateway').fill(subnet.gateway);
  await button('Opslaan').click();
  await expect(page.getByRole('alert')).toContainText('netwerkadres');
  await expect(page.getByLabel('Naam')).toHaveValue('Opslag');
  await page.getByLabel('CIDR').fill(subnet.cidr);
  await button('Opslaan').click();
  await button('Wijzigen').click();
  await page.getByLabel('Naam').fill('Tijdelijk');
  await button('Annuleren').click();
  await expect(page.getByRole('heading', { name: 'Opslag' })).toBeVisible();
  await button('Wijzigen').click();
  await page.getByLabel('Naam').fill('Archief');
  await button('Opslaan').click();
  await expect(page.getByRole('heading', { name: 'Archief' })).toBeVisible();
  await page.reload();
  for (const accept of [false, true, true]) {
    page.once('dialog', async dialog => {
      expect(dialog.message()).toContain('Archief');
      expect(dialog.message()).toContain(subnet.cidr);
      await (accept ? dialog.accept() : dialog.dismiss());
    });
    await button('Verwijderen').click();
    if (accept && linked) {
      await expect(page.getByRole('alert')).toContainText('koppelingen');
      await expect(page.getByRole('heading', { name: 'Archief' })).toBeVisible();
      linked = false;
    }
  }
  await expect(page.getByText('Nog geen subnetten op deze locatie.')).toBeVisible();
  await page.reload();
  await expect(page.getByText('Nog geen subnetten op deze locatie.')).toBeVisible();
});

test('mobiele lezer ziet laadstatus, herstelt een fout en bekijkt subnetgegevens', async ({ page }) => {
  await session(page, 'viewer');
  await page.setViewportSize({ width: 320, height: 800 });
  const pending = Promise.withResolvers();
  await page.route('**/api/v1/locations/2/subnets', route => route.fulfill({ json: [subnet] }));
  await page.route('**/api/v1/locations/2/subnets', async route => {
    await pending.promise;
    await route.fulfill({ status: 503 });
  }, { times: 1 });
  await page.goto('/');
  await page.getByRole('button', { name: 'Menu' }).click();
  await page.getByRole('link', { name: 'Netwerken' }).click();
  await expect(page.getByText('Subnetten laden…')).toBeVisible();
  pending.resolve(undefined);
  await expect(page.getByRole('alert')).toContainText('laden is mislukt');
  await page.getByRole('button', { name: 'Opnieuw proberen' }).click();
  const group = page.getByRole('region', { name: 'Subnetten van Lab' });
  for (const value of ['Opslag', subnet.cidr, '30', subnet.gateway]) {
    await expect(group.getByText(value, { exact: true })).toBeVisible();
  }
  await expect(group.getByRole('button')).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
});

test('annuleren na een verouderde wijziging behoudt de herlaadinstructie', async ({ page }) => {
  await session(page, 'admin');
  const second = { ...subnet, id: 4, name: 'Beheer', cidr: '10.0.1.0/24', gateway: '10.0.1.1' };
  await page.route('**/locations/2/subnets', route => route.fulfill({ json: [subnet, second] }));
  await page.route('**/subnets/3?revision=1', route => route.fulfill({ status: 412 }));
  await page.goto('/');
  await page.getByRole('link', { name: 'Netwerken' }).click();
  await page.getByRole('article').filter({ hasText: subnet.name }).getByRole('button', { name: 'Wijzigen' }).click();
  await page.getByLabel('Naam').fill('Archief');
  await page.getByRole('button', { name: 'Opslaan' }).click();
  const instruction = page.getByRole('alert').filter({ hasText: 'Herlaad de pagina' });
  await expect(instruction).toBeVisible();
  await page.getByRole('button', { name: 'Annuleren' }).click();
  const other = page.getByRole('article').filter({ hasText: second.name });
  const remove = other.getByRole('button', { name: 'Verwijderen' });
  await expect(remove).toBeDisabled();
  await expect(other.getByRole('button', { name: 'Wijzigen' })).toBeDisabled();
  await expect(page.getByRole('button', { name: 'Subnet toevoegen' })).toBeDisabled();
  await expect(instruction).toBeVisible();
  await page.reload();
  await expect(remove).toBeEnabled();
  await expect(instruction).toHaveCount(0);
});

for (const outcome of [412, 404, 'verbinding verbroken']) {
  test(`verwijderen bij ${outcome} vereist herladen van de subnetlijst`, async ({ page }) => {
    await session(page, 'admin');
    let rows = [subnet];
    await page.route('**/locations/2/subnets', route => route.fulfill({ json: rows }));
    await page.route('**/subnets/3?revision=1', route => {
      expect(route.request().method()).toBe('DELETE');
      rows = outcome === 412 ? [{ ...subnet, name: 'Archief', revision: 2 }] : [];
      return typeof outcome === 'number' ? route.fulfill({ status: outcome }) : route.abort();
    });
    await page.goto('/');
    await page.getByRole('link', { name: 'Netwerken' }).click();
    const remove = page.getByRole('button', { name: 'Verwijderen' });
    const add = page.getByRole('button', { name: 'Subnet toevoegen' });
    page.once('dialog', dialog => dialog.accept());
    await remove.click();
    await expect(page.getByRole('alert')).toContainText('Herlaad de pagina');
    await expect(page.getByRole('heading', { name: subnet.name })).toBeVisible();
    await expect(remove).toBeDisabled();
    await expect(page.getByRole('button', { name: 'Wijzigen' })).toBeDisabled();
    await expect(add).toBeDisabled();

    await page.reload();
    if (outcome === 412) {
      await expect(page.getByRole('heading', { name: 'Archief' })).toBeVisible();
      await expect(remove).toBeEnabled();
    } else {
      await expect(page.getByText('Nog geen subnetten op deze locatie.')).toBeVisible();
    }
    await expect(add).toBeEnabled();
    await expect(page.getByRole('alert')).toHaveCount(0);
  });
}

/** @param {import("@playwright/test").Page} page */
async function addressInventory(page) {
  await session(page, 'admin');
  const device = { ...location, id: 8, location_id: 2, name: 'Server', hostname: 'server.lab', ip: '192.0.2.1' };
  await page.route('**/api/v1/devices', route => route.fulfill({ json: [device] }));
  await page.route('**/api/v1/devices/8/services', route => route.fulfill({ json: [] }));
  await page.route('**/api/v1/locations/2/subnets', route => route.fulfill({ json: [{ ...subnet, vlan_id: 10 }, { ...subnet, id: 4, vlan_id: 20 }] }));
}

test('twee apparaatinterfaces blijven na herladen afzonderlijk los te koppelen', async ({ page }) => {
  await addressInventory(page);
  /** @type {import('../src/lib/api/index').Address[]} */
  let addresses = [];
  await page.route('**/api/v1/devices/8/addresses', route => {
    if (route.request().method() === 'GET') return route.fulfill({ json: addresses });
    const row = { ...route.request().postDataJSON(), id: addresses.length + 1 };
    addresses.push(row);
    return route.fulfill({ status: 201, json: row });
  });
  await page.route('**/api/v1/devices/8/addresses/1', route => {
    expect(route.request().method()).toBe('DELETE');
    addresses = addresses.filter(row => row.id !== 1);
    return route.fulfill({ status: 204 });
  });
  await page.goto('/');
  const interfaces = page.getByRole('button', { name: 'Netwerkinterfaces' });
  await interfaces.click();
  const panel = page.getByRole('region', { name: 'Netwerkinterfaces van Server' });
  for (const [iface, ip, label] of [
    ['eth0', '10.0.0.2', '#3 — Opslag (10.0.0.0/24) · VLAN 10'],
    ['eth1', '10.0.0.3', '#4 — Opslag (10.0.0.0/24) · VLAN 20']
  ]) {
    await panel.getByLabel('Interfacenaam').fill(iface);
    await panel.getByLabel('Subnet').selectOption({ label });
    await panel.getByLabel('IP-adres', { exact: true }).fill(ip);
    await panel.getByRole('button', { name: 'Koppelen', exact: true }).click();
    await expect(panel.getByText(iface + ' · ' + ip + ' · ' + label, { exact: false })).toBeVisible();
  }
  await page.reload();
  await interfaces.click();
  await panel.getByRole('button', { name: 'Loskoppelen' }).first().click();
  await expect(panel.getByText(/eth0 ·/)).toHaveCount(0);
  await expect(panel.getByText(/eth1 · 10.0.0.3 · #4 — Opslag/)).toBeVisible();
  await expect(page.getByText(/server.lab · 192.0.2.1/)).toBeVisible();
});

for (const operation of ['assign', 'detach', 'refresh']) {
  test(`inventaris blijft vergrendeld tijdens ${operation}`, async ({ page }) => {
    await addressInventory(page);
    const row = { id: 1, interface: 'eth0', subnet_id: 3, address: '10.0.0.2' };
    let detached = false;
    const pending = Promise.withResolvers();
    await page.route('**/devices/8/addresses', async route => {
      if (route.request().method() === 'POST') {
        await pending.promise;
        return route.fulfill({ status: 409 });
      }
      if (detached) await pending.promise;
      return route.fulfill({ json: detached ? [] : [row] });
    });
    await page.route('**/devices/8/addresses/1', async route => {
      if (operation === 'detach') {
        await pending.promise;
        return route.fulfill({ status: 500 });
      }
      detached = true;
      return route.fulfill({ status: 204 });
    });
    await page.goto('/');
    const toggle = page.getByRole('button', { name: 'Netwerkinterfaces' });
    await toggle.click();
    const panel = page.getByRole('region', { name: 'Netwerkinterfaces van Server' });
    const address = panel.getByLabel('IP-adres', { exact: true });
    if (operation === 'assign') {
      await panel.getByLabel('Interfacenaam').fill('eth1');
      await panel.getByLabel('Subnet').selectOption('4');
      await address.fill('10.0.0.3');
      await panel.getByRole('button', { name: 'Koppelen', exact: true }).click();
    } else {
      await panel.getByRole('button', { name: 'Loskoppelen' }).click();
      if (operation === 'refresh') await expect(panel.getByRole('button', { name: 'Loskoppelen' })).toHaveCount(0);
    }
    const edit = page.getByRole('button', { name: 'Apparaat wijzigen' });
    await expect(edit).toBeDisabled();
    await expect(toggle).toBeDisabled();
    pending.resolve(undefined);
    await expect(edit).toBeEnabled();
    if (operation === 'assign') {
      await expect(panel.getByRole('alert')).toContainText('al gekoppeld');
      await expect(address).toHaveValue('10.0.0.3');
      await expect(panel.getByLabel('Subnet')).toHaveValue('4');
    } else if (operation === 'detach') {
      await expect(panel.getByRole('alert')).toContainText('Herlaad de adressen');
      await expect(panel.getByRole('button', { name: 'Loskoppelen' })).toBeEnabled();
    } else {
      await expect(panel.getByText('Geen gekoppelde adressen.')).toBeVisible();
    }
  });
}
