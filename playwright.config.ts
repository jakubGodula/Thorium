import { defineConfig, devices } from '@playwright/test';

const slowMo = Number(process.env.PRESENTATION_SLOW_MO ?? 0);

export default defineConfig({
	testDir: './tests/e2e',
	timeout: 90_000,
	expect: { timeout: 10_000 },
	fullyParallel: false,
	reporter: [['list']],
	use: {
		baseURL: process.env.THORIUM_UI_URL ?? 'http://127.0.0.1:5173',
		viewport: { width: 1440, height: 900 },
		launchOptions: {
			slowMo
		},
		video: process.env.RECORD_VIDEO ? 'on' : 'off',
		trace: 'retain-on-failure'
	},
	projects: [
		{
			name: 'chromium',
			use: { ...devices['Desktop Chrome'] }
		}
	],
	webServer: {
		command: './demo/record_walkthrough.sh --auto-seed',
		url: 'http://127.0.0.1:5173',
		reuseExistingServer: true,
		timeout: 60_000
	}
});

