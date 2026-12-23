import type { Locator } from '@playwright/test';

/** Complete the layout before deriving coordinates for manual mouse input. No
 *  font arrives later: playwright.config.ts keeps the browser off the network. */
export async function chartBounds(canvas: Locator): Promise<{
  x: number; y: number; width: number; height: number;
}> {
  await canvas.page().evaluate(() => new Promise<void>((resolve) => {
    requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
  }));
  const box = await canvas.boundingBox();
  if (!box) throw new Error('chart canvas has no bounding box');
  return box;
}
