// FEAT-UI-STATE-001 — loads the workspace state once, before anything that uses
// it is shown, and saves it a moment after it changes. Components read and
// change one part of it with `useRemembered`, which works like `useState`.

import React, { createContext, useContext, useEffect, useState } from 'react';
import { defaultWorkspaceState, readWorkspaceState, type WorkspaceState } from '../services/workspaceState';
import { db, isTauri } from '../tauri-client/dataClient';

/** Long enough to join the keystrokes of one edit. */
export const SAVE_DELAY_MS = 400;

export interface RememberedStore {
  /** The current value, for a component that starts or starts again. */
  recall<K extends keyof WorkspaceState>(key: K): WorkspaceState[K];
  remember<K extends keyof WorkspaceState>(key: K, value: WorkspaceState[K]): void;
  /** Save now what is waiting to be saved. */
  flush(): void;
}

export function rememberedStore(initial: WorkspaceState, save: (text: string) => Promise<unknown>): RememberedStore {
  let state = initial;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let last: Promise<unknown> = Promise.resolve();
  const flush = () => {
    if (timer === null) return;
    clearTimeout(timer);
    timer = null;
    const text = JSON.stringify(state);
    // One at a time, so that an older state can never be written last. A failed
    // save loses only convenience; the next change tries again.
    last = last.then(() => save(text)).catch(() => undefined);
  };
  return {
    recall: (key) => state[key],
    remember(key, value) {
      if (Object.is(state[key], value)) return;
      state = { ...state, [key]: value };
      if (timer !== null) clearTimeout(timer);
      timer = setTimeout(flush, SAVE_DELAY_MS);
    },
    flush,
  };
}

/** Without a provider everything starts at its default and nothing is saved. */
const forgetful = () => rememberedStore(defaultWorkspaceState(), async () => undefined);
const Store = createContext<RememberedStore>(forgetful());

export function RememberedState({ children }: { children: React.ReactNode }): React.ReactElement {
  const [store, setStore] = useState<RememberedStore | null>(() => (isTauri() ? null : forgetful()));

  useEffect(() => {
    if (store) return;
    let current = true;
    db.getUiState().then(
      (text) => rememberedStore(readWorkspaceState(text), db.saveUiState),
      // Not read is not the same as empty: saving now could replace a good state.
      () => forgetful(),
    ).then((loaded) => { if (current) setStore(loaded); });
    return () => { current = false; };
  }, [store]);

  useEffect(() => {
    if (!store) return;
    window.addEventListener('pagehide', store.flush);
    return () => {
      window.removeEventListener('pagehide', store.flush);
      store.flush();
    };
  }, [store]);

  if (!store) return <div role="status" style={{ fontSize: 12 }}>載入工作區…</div>;
  return <Store.Provider value={store}>{children}</Store.Provider>;
}

export function useRemembered<K extends keyof WorkspaceState>(
  key: K,
): [WorkspaceState[K], React.Dispatch<React.SetStateAction<WorkspaceState[K]>>] {
  const store = useContext(Store);
  const [value, setValue] = useState(() => store.recall(key));
  useEffect(() => store.remember(key, value), [store, key, value]);
  return [value, setValue];
}
