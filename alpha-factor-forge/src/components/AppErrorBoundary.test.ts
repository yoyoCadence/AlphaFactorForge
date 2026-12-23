import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { AppErrorBoundary, ErrorFallback, describeError } from './AppErrorBoundary';

// Catching a real render failure needs a browser: e2e/error-boundary.spec.ts.
describe('AppErrorBoundary', () => {
  it('renders its children untouched while nothing fails', () => {
    const html = renderToStaticMarkup(createElement(AppErrorBoundary, null, createElement('p', null, 'app')));
    expect(html).toBe('<p>app</p>');
  });

  it('switches to the fallback for any thrown value, including null', () => {
    for (const thrown of [new Error('boom'), 'boom', null, undefined]) {
      expect(AppErrorBoundary.getDerivedStateFromError(thrown)).toEqual({ error: thrown, failed: true });
    }
  });

  it('shows the failure as escaped text with a reload button', () => {
    const html = renderToStaticMarkup(
      createElement(ErrorFallback, { error: '<img src=x>', onReload: () => {} }),
    );
    expect(html).toContain('role="alert"');
    expect(html).toContain('&lt;img src=x&gt;');
    expect(html).not.toContain('<img');
    expect(html).toContain('重新載入</button>');
  });

  it('describes errors and other thrown values', () => {
    expect(describeError(new TypeError('no rows'))).toContain('TypeError: no rows');
    const bare = new TypeError('no rows');
    bare.stack = undefined;
    expect(describeError(bare)).toBe('TypeError: no rows');
    const webkit = new TypeError('no rows');
    webkit.stack = 'render@app.js:1:2';
    expect(describeError(webkit)).toBe('TypeError: no rows\nrender@app.js:1:2');
    expect(describeError('plain')).toBe('plain');
    expect(describeError(null)).toBe('null');
    expect(describeError(Object.create(null))).toBe('unknown error');
  });
});
