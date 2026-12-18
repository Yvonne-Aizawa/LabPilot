import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

test('identity request displays empty errors and replaces them on retry', async () => {
  const html = await readFile(new URL('../src/docs.html', import.meta.url), 'utf8');
  const [, script] = html.match(/<script type="module">([\s\S]*?)<\/script>/);
  const routes = { append(card) { this.card = card; } };
  const document = {
    querySelector: selector => selector === '#routes' ? routes : { href: '/api/v1/openapi.json' },
    createElement: () => ({
      setAttribute() {},
      append(...children) { this.children = children; },
    }),
  };
  const path = '/api/v1/auth/me';
  const responses = [
    new Response(null, { status: 401 }),
    Response.json({ username: 'admin' }),
  ];
  const fetch = async url => {
    if (url === '/api/v1/openapi.json') {
      return Response.json({ paths: { [path]: { get: { summary: 'Identiteit' } } } });
    }
    assert.equal(url, path);
    return responses.shift();
  };

  const run = new Function('document', 'fetch', 'return (async () => {' + script + '})();');
  await run(document, fetch);
  const [, , button, result] = routes.card.children;
  await button.onclick();
  assert.equal(result.textContent, 'HTTP 401');
  assert.equal(button.disabled, false);
  await button.onclick();
  assert.equal(result.textContent, 'HTTP 200\n{\n  "username": "admin"\n}');
});
