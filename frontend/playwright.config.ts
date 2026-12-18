import { defineConfig } from '@playwright/test';

import { existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';

const runtime = resolve(import.meta.dirname, '.propr-chromium');
if (existsSync(runtime)) {
  const arch = execFileSync('dpkg-architecture', ['-qDEB_HOST_MULTIARCH'], { encoding: 'utf8' }).trim();
  process.env.LD_LIBRARY_PATH = [
    `${runtime}/usr/lib/${arch}`, `${runtime}/lib/${arch}`, process.env.LD_LIBRARY_PATH
  ].filter(Boolean).join(':');
}

export default defineConfig({
  reporter: process.env.GITHUB_ACTIONS ? [['list'], ['html', { open: 'never' }]] : 'list',
  testDir: './tests',
  testMatch: '**/*.spec.mjs',
  use: { baseURL: 'http://127.0.0.1:4173' },
  webServer: {
    command: 'npm run dev -- --host 127.0.0.1 --port 4173 --strictPort',
    url: 'http://127.0.0.1:4173'
  }
});
