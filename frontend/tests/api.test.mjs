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
