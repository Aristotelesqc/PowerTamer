import { invoke } from '@tauri-apps/api/core';
import { createContext } from 'svelte';

interface Admission {
  eligible: boolean;
  profile: string | null;
  connection_epoch: string | null;
}

export async function admitted(epoch: string): Promise<boolean> {
  try {
    const result = await invoke<Admission>('exploration_admission');
    return result.eligible && result.profile === 'exploratory' && result.connection_epoch === epoch;
  } catch {
    return false;
  }
}

export function explorationSession(epoch: string) {
  let live = true;
  return {
    close: () => { live = false; },
    async read(key: string): Promise<string | null> {
      if (!live) throw new Error('EXPLORATION_REVOKED');
      const value = await invoke<string | null>('exploration_get', { connectionEpoch: epoch, key });
      if (!await admitted(epoch) || !live) throw new Error('EXPLORATION_REVOKED');
      return value;
    },
    async write(key: string, value: string): Promise<void> {
      if (!live) throw new Error('EXPLORATION_REVOKED');
      await invoke('exploration_set', { connectionEpoch: epoch, key, value });
      if (!await admitted(epoch) || !live) throw new Error('EXPLORATION_REVOKED');
    },
  };
}

/** Shared storage key for a simulated module preference within the verified session. */
export function modulePreferenceKey(id: string): string {
  return 'module.' + id;
}

export const [useExploration, setExploration] = createContext<ReturnType<typeof explorationSession>>();
