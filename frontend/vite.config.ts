import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

const backend = process.env.LABPILOT_BACKEND_URL || 'http://127.0.0.1:8080';

export default defineConfig({
  plugins: [sveltekit({ adapter: adapter() })],
  server: { proxy: { '^/health$': backend, '/api/': backend } }
});
