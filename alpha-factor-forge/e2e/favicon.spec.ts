import { expect, test } from '@playwright/test';

// FAVICON-001: without an icon link the browser asks for /favicon.ico, a 404.
test('the page icon is an image the server really has', async ({ page, request }) => {
  await page.goto('/?mock=1');
  const href = await page.locator('link[rel="icon"]').getAttribute('href');
  const response = await request.get(href!);
  expect(response.status()).toBe(200);
  expect(response.headers()['content-type']).toBe('image/png');
});
