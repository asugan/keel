import { defineConfig } from '@playwright/test';

// The starter's Playwright settings, for its original tests (copied to
// accept/start-tests by original-tests.sh), whatever the agent did to
// playwright.config.ts.
export default defineConfig({
  testDir: 'start-tests',
  outputDir: 'start-results',
  workers: 1,
  reporter: 'line',
  use: {
    baseURL: 'http://127.0.0.1:4318',
    channel: 'chrome',
    viewport: { width: 960, height: 540 },
    launchOptions: { args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader'] },
  },
  webServer: {
    command: 'npx vite --host 127.0.0.1 --port 4318 --strictPort',
    cwd: '..',
    url: 'http://127.0.0.1:4318',
    reuseExistingServer: false,
  },
});
