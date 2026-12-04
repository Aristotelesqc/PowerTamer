import { writable } from 'svelte/store';

export const settingsPages = ['status', 'general', 'keepAwake', 'tiers'] as const;
export type SettingsPage = typeof settingsPages[number];
type Section = SettingsPage | 'monitors' | 'cpu' | 'gpu' | 'profiles';

export interface ResolvedSetting {
  value: unknown;
  source_profile_id: string;
  source_revision: number;
  policy_layer: string;
  conflict_or_skip_reason: string | null;
}

export interface SectionSnapshot {
  section: Section;
  revision: number;
  capability: {
    write_role: 'authorized_writer' | 'read_only_yielding' | 'unsupported';
    unavailable_reason: string | null;
    owner_hint: string | null;
    simulated?: boolean;
  };
  observed_context: Record<string, unknown>;
  effective_tier_and_control: {
    effective_tier: string;
    control_mode: string;
    tiers_enabled: boolean;
    passive_yielded: boolean;
    cause_code: string;
    simulated?: boolean;
  };
  desired_settings: {
    profile_id: string;
    values: Partial<Record<string, ResolvedSetting>>;
  };
  verified_applied_settings: readonly unknown[];
  actions: { action_id: string; allowed: boolean; unavailable_reason: string | null }[];
}

interface SectionList {
  sections: SectionSnapshot[];
}

interface SectionChangeEvent {
  payload: { snapshot: SectionSnapshot };
}

export type Patch = { op: 'override'; value: string | number | boolean | null } |
  { op: 'inherit' | 'release' };

export type PatchNotice = {
  section: Section;
  kind: 'stale' | 'interrupted' | 'rejected';
  code?: string;
};

interface ClientState {
  connection: 'loading' | 'connected' | 'disconnected';
  snapshots: Partial<Record<Section, SectionSnapshot>>;
  pending?: Section;
  notice?: PatchNotice;
}

interface Transport {
  invoke<T>(command: string, args: { params: object }): Promise<T>;
  listen<T>(
    name: string,
    handle: (event: { payload: T }) => void,
    options: { target: { kind: 'WebviewWindow'; label: string } },
  ): Promise<() => void>;
}

function errorCode(error: unknown): string | undefined {
  if (typeof error !== 'object' || !error || !('error_code' in error)) return;
  if (typeof error.error_code !== 'string') return;
  if (error.error_code === 'degraded' && 'details' in error &&
      typeof error.details === 'object' && error.details &&
      'unavailable_reason' in error.details && error.details.unavailable_reason === 'pipe_unavailable') {
    return 'pipe_unavailable';
  }
  return error.error_code;
}

// Only definitive rejections let the window keep accepting writes without a fresh read.
const rejections = new Set([
  'invalid_params', 'out_of_bounds', 'invariant_violation', 'action_unavailable',
  'unauthorized_writer', 'unknown_section', 'unknown_method', 'queue_full',
]);

export function createSectionClient({ invoke, listen }: Transport) {
  let current: ClientState = { connection: 'loading', snapshots: {} };
  const state = writable(current);
  const listeners: (() => void)[] = [];
  // A restarted core can reuse revisions from an earlier connection.
  let generation = 0;
  let readingList = false;
  let closed = false;

  function update(changes: Partial<ClientState>): void {
    current = { ...current, ...changes };
    state.set(current);
  }

  function accept(snapshot: SectionSnapshot): void {
    const prior = current.snapshots[snapshot.section];
    if (!prior || snapshot.revision > prior.revision) {
      update({ snapshots: { ...current.snapshots, [snapshot.section]: snapshot } });
    }
  }

  function disconnect(): void {
    generation += 1;
    const notice = current.pending && !current.notice
      ? { section: current.pending, kind: 'interrupted' as const }
      : current.notice;
    update({ connection: 'disconnected', snapshots: {}, notice });
  }

  function resync(list: SectionList | null): void {
    if (closed) return;
    if (list === null) {
      disconnect();
      return;
    }
    generation += 1;
    update({
      connection: 'connected',
      snapshots: Object.fromEntries(list.sections.map((snapshot) => [snapshot.section, snapshot])),
    });
  }

  async function refresh(): Promise<void> {
    if (closed || readingList || current.pending) return;
    readingList = true;
    if (current.connection !== 'connected') update({ connection: 'loading' });
    const requestedGeneration = generation;
    const options = { target: { kind: 'WebviewWindow' as const, label: 'main' } };
    try {
      if (listeners.length === 0) {
        listeners.push(await listen<SectionList | null>('sections-resynced', ({ payload }) => {
          resync(payload);
        }, options));
        listeners.push(await listen<SectionChangeEvent>('section-changed', ({ payload }) => {
          if (!closed && current.connection === 'connected') accept(payload.payload.snapshot);
        }, options));
      }
      if (closed) return;
      const list = await invoke<SectionList>('section_list', { params: { sections: settingsPages } });
      if (closed || generation !== requestedGeneration) return;
      for (const snapshot of list.sections) accept(snapshot);
      update({ connection: 'connected' });
    } catch {
      if (listeners.length < 2) listeners.splice(0).forEach((unlisten) => unlisten());
      if (!closed && generation === requestedGeneration) disconnect();
    } finally {
      readingList = false;
      if (closed) listeners.splice(0).forEach((unlisten) => unlisten());
    }
  }

  async function patch(snapshot: SectionSnapshot, field: string, operation: Patch): Promise<void> {
    const { section } = snapshot;
    if (closed || current.connection !== 'connected' || current.pending) return;
    if (current.snapshots[section] !== snapshot) {
      update({ notice: { section, kind: 'stale' } });
      return;
    }
    const requestedGeneration = generation;
    const sameConnection = () => !closed && generation === requestedGeneration;
    update({ pending: section, notice: undefined });
    try {
      const confirmed = await invoke<SectionSnapshot>('section_patch', {
        params: { section, expected_revision: snapshot.revision, patches: { [field]: operation } },
      });
      if (sameConnection()) accept(confirmed);
    } catch (error) {
      if (!sameConnection()) return;
      const code = errorCode(error);
      if (code === 'revision_conflict' || code === 'action_unavailable' || code === 'unauthorized_writer') {
        update({ notice: { section, kind: code === 'revision_conflict' ? 'stale' : 'rejected', code } });
        try {
          const fresh = await invoke<SectionSnapshot>('section_get', { params: { section } });
          if (sameConnection()) accept(fresh);
        } catch {
          if (sameConnection()) disconnect();
        }
      } else if (code && rejections.has(code)) {
        update({ notice: { section, kind: 'rejected', code } });
      } else {
        disconnect();
      }
    } finally {
      if (!closed) update({ pending: undefined });
    }
  }

  return {
    state: { subscribe: state.subscribe },
    refresh,
    patch,
    dismissNotice: () => update({ notice: undefined }),
    close() {
      closed = true;
      listeners.splice(0).forEach((unlisten) => unlisten());
    },
  };
}
