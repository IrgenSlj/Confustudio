import { defineConfig, devices } from '@playwright/test';

// Runs against the production build served by `vite preview`. Audio starts
// from a real click, as it must for users.
// Locally: the installed Chrome only (no browser downloads). In CI also
// Firefox and WebKit (Safari's engine), installed by the workflow.
const chrome = { name: 'chrome', use: { ...devices['Desktop Chrome'], channel: 'chrome' } };
const projects = process.env.CI
  ? [
      chrome,
      { name: 'firefox', use: { ...devices['Desktop Firefox'] } },
      { name: 'webkit', use: { ...devices['Desktop Safari'] } },
      { name: 'phone', use: { ...devices['iPhone 13'], defaultBrowserType: 'webkit' as const } },
    ]
  : [chrome, { name: 'phone-chrome', use: { ...devices['Pixel 7'], channel: 'chrome' } }];

export default defineConfig({
  testDir: 'e2e',
  timeout: 30_000,
  // One retry in CI: headless WebKit is timing-flaky; retries show as "flaky".
  retries: process.env.CI ? 1 : 0,
  use: { baseURL: 'http://localhost:5291', screenshot: 'only-on-failure', trace: 'retain-on-failure' },
  projects,
  webServer: {
    command: 'npx vite preview',
    url: 'http://localhost:5291',
    reuseExistingServer: !process.env.CI,
  },
});
