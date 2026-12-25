import { defineConfig } from '@playwright/test'

const browserPath = process.env.E2E_BROWSER_PATH || undefined

export default defineConfig({
  testDir: './e2e',
  timeout: 60_000,
  expect: { timeout: 10_000 },
  fullyParallel: false,
  workers: 1,
  reporter: [['list']],
  use: {
    baseURL: process.env.E2E_BASE_URL || 'http://127.0.0.1:5173',
    headless: true,
    viewport: { width: 1440, height: 1000 },
    ...(browserPath ? { launchOptions: { executablePath: browserPath } } : {}),
    trace: 'retain-on-failure',
  },
})
