import { expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { ProgressBar } from './DiscoveryPanel';

// The mock runner of the E2E tests never fails or skips a candidate.
it('shows failed and skipped candidates apart from completed ones', () => {
  const html = renderToStaticMarkup(
    <ProgressBar counts={{
      totalCandidates: 10, queuedCandidates: 4, runningCandidates: 1,
      completedCandidates: 2, failedCandidates: 1, skippedCandidates: 2,
    }} />,
  );
  expect(html).toContain('aria-valuemax="10" aria-valuenow="5"');
  expect([...html.matchAll(/width:(\d+)%/g)].map((match) => match[1])).toEqual(['20', '30']);
});
