import { chromium, type FullConfig } from '@playwright/test';

/** The dev server compiles the app on its first load, which on a cold, busy
 *  machine takes most of a test's time limit. Load it once before the tests. */
export default async function warmUp({ projects: [{ use }] }: FullConfig): Promise<void> {
  const browser = await chromium.launch(use.launchOptions);
  const page = await browser.newPage({ baseURL: use.baseURL });
  await page.goto('/?mock=1', { timeout: 120_000 });
  await browser.close();
}
