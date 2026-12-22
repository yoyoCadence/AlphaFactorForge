// Own one module worker per job. Terminate on every terminal outcome; after
// cancellation the next run creates a fresh worker, with no shared callbacks.
import type { BacktestWorkerPayloads, BacktestWorkerRequest, BacktestWorkerResponse } from '../workers/backtest.worker';

export class JobCancelledError extends Error {
  constructor() {
    super('計算已取消');
    this.name = 'JobCancelledError';
  }
}

export interface WorkerJob<Result> {
  promise: Promise<Result>;
  cancel: () => void;
}

/** Send one request and settle with the payload of its `answer` message. */
export function runInWorker<Type extends keyof BacktestWorkerPayloads>(request: BacktestWorkerRequest, answer: Type): WorkerJob<BacktestWorkerPayloads[Type]> {
  const worker = new Worker(new URL('../workers/backtest.worker.ts', import.meta.url), { type: 'module' });
  let cancel = (): void => {};
  const promise = new Promise<BacktestWorkerPayloads[Type]>((resolve, reject) => {
    let settled = false;
    const cleanup = (): void => {
      settled = true;
      worker.onmessage = null;
      worker.onerror = null;
      worker.onmessageerror = null;
      worker.terminate();
    };
    const fail = (error: unknown): void => {
      if (settled) return;
      cleanup();
      reject(error);
    };
    cancel = () => fail(new JobCancelledError());
    worker.onmessage = (event: MessageEvent<BacktestWorkerResponse>): void => {
      if (settled || event.data.jobId !== request.jobId) return;
      if (event.data.type === answer) {
        cleanup();
        resolve(event.data.payload as BacktestWorkerPayloads[Type]);
      } else if (event.data.type === 'error') {
        fail(new Error(event.data.payload));
      }
    };
    worker.onerror = (event): void => {
      event.preventDefault();
      fail(new Error(event.message || '背景計算執行失敗'));
    };
    worker.onmessageerror = () => fail(new Error('無法讀取背景計算的回應'));
    try {
      worker.postMessage(request);
    } catch (error) {
      fail(error);
    }
  });
  return { promise, cancel: () => cancel() };
}
