// nexxo-fp: ea71cbaf
import { defineConfig } from '@playwright/test';

/**
 * Expects the stack to be up already: Rust API on 8080 (or API_ORIGIN) and the
 * vite dev server on 5173. `scripts/dev.sh` starts both.
 */
export default defineConfig({
	testDir: './e2e',
	timeout: 45_000,
	expect: { timeout: 10_000 },
	workers: 1,
	use: {
		baseURL: process.env.BASE_URL ?? 'http://localhost:5173',
		trace: 'retain-on-failure'
	},
	reporter: [['list']]
});
