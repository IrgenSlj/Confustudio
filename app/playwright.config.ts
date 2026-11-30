import { defineConfig } from '@playwright/test';

// Runs against the production build served by `vite preview`, in the
// installed Chrome (no browser download). Autoplay is allowed so audio can
// start without a real user gesture.
export default defineConfig({
  testDir: 'e2e',
  timeout: 30_000,
  use: {
    baseURL: 'http://localhost:5291',
    channel: 'chrome',
    launchOptions: { args: ['--autoplay-policy=no-user-gesture-required'] },
  },
  webServer: {
    command: 'npx vite preview',
    url: 'http://localhost:5291',
    reuseExistingServer: !process.env.CI,
  },
});
