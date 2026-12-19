import assert from 'node:assert/strict';
import test from 'node:test';
import { checkServer, createClient } from '../src/lib/api/index.ts';

test('een nieuwe controle herstelt na een netwerkfout', async () => {
  let online = false;
  /** @type {Array<RequestInfo | URL>} */
  const routes = [];
  const client = createClient(async path => {
    routes.push(path);
    if (!online) throw new TypeError('fetch failed');
    return Response.json(path === '/health' ? { status: 'ok' } : { version: '0.1.0' });
  });
  const first = await checkServer(client);
  assert.equal(first.connected, false);
  assert.match(first.healthError, /Controleer of de server draait/);
  online = true;
  assert.deepEqual(await checkServer(client), {
    connected: true, healthError: '', version: '0.1.0', versionError: ''
  });
  assert.deepEqual(routes, ['/health', '/api/v1/version', '/health', '/api/v1/version']);
});

test('een fout bij versie ophalen behoudt de bereikbaarheid', async () => {
  const client = createClient(async path => path === '/health'
    ? Response.json({ status: 'ok' })
    : new Response(null, { status: 503 }));
  const result = await checkServer(client);
  assert.equal(result.connected, true);
  assert.equal(result.version, '');
  assert.match(result.versionError, /503/);
});

test('een hangend verzoek wordt afgebroken', async () => {
  const client = createClient((_, options) => new Promise((_, reject) => {
    options?.signal?.addEventListener('abort', () => reject(options?.signal?.reason));
  }), 5);
  await assert.rejects(client.health(), /niet binnen de tijd/);
});

test('ongeldige JSON, status en versie worden afgewezen', async () => {
  await assert.rejects(createClient(async () => new Response('<html>')).health(), /ongeldig/);
  await assert.rejects(createClient(async () => Response.json({ status: 'down' })).health(), /onbekende status/);
  for (const version of [null, 42, ' ']) {
    await assert.rejects(createClient(async () => Response.json({ version })).version(), /geldige versie/);
  }
});

test('auth gebruikt relatieve routes, sessiecookies en CSRF bij beide POST-verzoeken', async () => {
  /** @type {Array<RequestInit & { path: RequestInfo | URL }>} */
  const calls = [];
  const identity = { username: 'demo', role: 'viewer' };
  const client = createClient(async (path, options) => {
    calls.push({ path, ...options });
    return path === '/api/v1/auth/me' ? Response.json(identity) : new Response(null, { status: 204 });
  });
  await client.login('demo', 'test');
  assert.deepEqual(await client.me(), identity);
  await client.logout();
  assert.deepEqual(calls.map(call => call.path), [
    '/api/v1/auth/login', '/api/v1/auth/me', '/api/v1/auth/logout'
  ]);
  assert.ok(typeof calls[0].body === 'string');
  assert.deepEqual(JSON.parse(calls[0].body), { username: 'demo', password: 'test' });
  assert.equal(new Headers(calls[0].headers).get('Content-Type'), 'application/json');
  for (const call of calls) assert.equal(call.credentials, 'same-origin');
  for (const call of [calls[0], calls[2]]) {
    assert.equal(call.method, 'POST');
    assert.equal(new Headers(call.headers).get('X-LabPilot-CSRF'), '1');
  }
});

test('auth behoudt HTTP-foutcodes en weigert een onvolledige identiteit', async () => {
  for (const status of [401, 429]) {
    const client = createClient(async () => new Response(null, { status }));
    await assert.rejects(client.login('demo', 'test'), { status });
  }
  const client = createClient(async () => Response.json({ username: 'demo' }));
  await assert.rejects(client.me(), /ongeldige identiteit/);
});

test('inventaris valideert lijsten en verstuurt wijzigingen met CSRF', async () => {
  /** @type {Array<RequestInit & { path: RequestInfo | URL }>} */
  const calls = [];
  const client = createClient(async (path, options) => {
    calls.push({ path, ...options });
    return options?.method === 'DELETE' ? new Response(null, { status: 204 }) : Response.json([]);
  });
  assert.deepEqual(await client.devices(), []);
  await client.remove('devices', 7, 3);
  assert.equal(calls[1].method, 'DELETE');
  assert.equal(calls[1].path, '/api/v1/devices/7?revision=3');
  assert.equal(new Headers(calls[1].headers).get('X-LabPilot-CSRF'), '1');
  await assert.rejects(createClient(async () => Response.json([{}])).locations(), /ongeldige inventaris/);
});
