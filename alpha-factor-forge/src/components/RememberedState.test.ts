import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { defaultWorkspaceState } from '../services/workspaceState';
import { rememberedStore, SAVE_DELAY_MS } from './RememberedState';

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); });

const saver = () => {
  const saved: { strategyName: string; holdout: boolean }[] = [];
  return { saved, save: vi.fn(async (text: string) => { saved.push(JSON.parse(text)); }) };
};

describe('rememberedStore', () => {
  it('saves once, a moment after the last of several changes', async () => {
    const { saved, save } = saver();
    const store = rememberedStore(defaultWorkspaceState(), save);
    store.remember('strategyName', 'a');
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS - 1);
    store.remember('strategyName', 'ab');
    store.remember('holdout', true);
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS - 1);
    expect(save).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(saved).toEqual([{ ...defaultWorkspaceState(), strategyName: 'ab', holdout: true }]);
    expect(store.recall('strategyName')).toBe('ab');
  });

  it('saves nothing when nothing changed', async () => {
    const { save } = saver();
    const store = rememberedStore(defaultWorkspaceState(), save);
    store.remember('holdout', false);
    store.flush();
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS * 2);
    expect(save).not.toHaveBeenCalled();
  });

  it('saves at once when flushed, and not again later', async () => {
    const { save } = saver();
    const store = rememberedStore(defaultWorkspaceState(), save);
    store.remember('holdout', true);
    store.flush();
    await vi.advanceTimersByTimeAsync(0);
    expect(save).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS * 2);
    expect(save).toHaveBeenCalledTimes(1);
  });

  it('waits for the save before, and survives one that fails', async () => {
    const calls: string[] = [];
    let fail: (error: Error) => void = () => undefined;
    const store = rememberedStore(defaultWorkspaceState(), (text) => {
      calls.push(JSON.parse(text).strategyName);
      return calls.length === 1 ? new Promise((_, reject) => { fail = reject; }) : Promise.resolve();
    });
    for (const name of ['first', 'second']) {
      store.remember('strategyName', name);
      await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    }
    expect(calls).toEqual(['first']);
    fail(new Error('database is locked'));
    await vi.advanceTimersByTimeAsync(0);
    expect(calls).toEqual(['first', 'second']);
  });
});
