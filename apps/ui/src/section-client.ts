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
  connection_epoch: string;
  capability: {
    scope: 'session' | 'machine';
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

type WriteOutcome = 'not_dispatched' | 'uncertain';

export type PatchNotice = {
  section: Section;
  field: string;
  kind: 'stale' | 'rejected' | WriteOutcome;
  code?: string;
  errorField?: string;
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

function rpcError(error: unknown): {
  error_code?: string;
  details?: { write_outcome?: WriteOutcome; field?: unknown };
} {
  return typeof error === 'object' && error !== null ? error : {};
}

function sameSetting(before: ResolvedSetting | undefined, after: ResolvedSetting | undefined): boolean {
  return !!before && !!after && Object.is(before.value, after.value) &&
    before.source_profile_id === after.source_profile_id &&
    before.source_revision === after.source_revision &&
    before.policy_layer === after.policy_layer &&
    before.conflict_or_skip_reason === after.conflict_or_skip_reason;
}

export function canRebaseFields(
  before: SectionSnapshot, after: SectionSnapshot, fields: readonly string[],
): boolean {
  const a = before.capability;
  const b = after.capability;
  return before.section === after.section &&
    before.connection_epoch === after.connection_epoch &&
    before.desired_settings.profile_id === after.desired_settings.profile_id &&
    a.scope === b.scope && a.write_role === 'authorized_writer' && a.write_role === b.write_role &&
    a.unavailable_reason === b.unavailable_reason && a.owner_hint === b.owner_hint &&
    a.simulated === b.simulated &&
    fields.every((key) =>
      sameSetting(before.desired_settings.values[key], after.desired_settings.values[key]),
    );
}

// Numeric fields explicitly opt into comparing evidence across section revisions.
export function canRebaseDraft(
  before: SectionSnapshot, after: SectionSnapshot, field: string, dependencies: readonly string[],
): boolean {
  return canRebaseFields(before, after, [field, ...dependencies]);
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
  let epoch: string | undefined;
  let readingList = false;
  let refreshAfterRead = false;
  let closed = false;

  function update(changes: Partial<ClientState>): void {
    current = { ...current, ...changes };
    state.set(current);
  }

  function accept(snapshot: SectionSnapshot, replaces?: SectionSnapshot): void {
    if (snapshot.connection_epoch !== epoch) return;
    const prior = current.snapshots[snapshot.section];
    if (!prior || snapshot.revision > prior.revision ||
        (prior === replaces && snapshot.revision === prior.revision)) {
      update({ snapshots: { ...current.snapshots, [snapshot.section]: snapshot } });
    }
  }

  function disconnect(): void {
    generation += 1;
    epoch = undefined;
    update({ connection: 'disconnected', snapshots: {} });
  }

  function resync(list: SectionList | null): void {
    if (closed) return;
    if (list === null) {
      disconnect();
      return;
    }
    const nextEpoch = list.sections[0]?.connection_epoch;
    if (current.connection === 'connected' && epoch === nextEpoch) {
      for (const snapshot of list.sections) accept(snapshot);
      return;
    }
    generation += 1;
    epoch = nextEpoch;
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
      epoch ??= list.sections[0]?.connection_epoch;
      for (const snapshot of list.sections) accept(snapshot);
      update({ connection: 'connected' });
    } catch {
      if (listeners.length < 2) listeners.splice(0).forEach((unlisten) => unlisten());
      if (!closed && generation === requestedGeneration) disconnect();
    } finally {
      readingList = false;
      if (closed) listeners.splice(0).forEach((unlisten) => unlisten());
      if (refreshAfterRead) {
        refreshAfterRead = false;
        if (current.connection !== 'connected') void refresh();
      }
    }
  }

  function patch(snapshot: SectionSnapshot, field: string, operation: Patch, dependencies?: readonly string[]) {
    return writePatch(snapshot, { [field]: operation }, field, dependencies && [field, ...dependencies]);
  }

  async function patchMany(
    snapshot: SectionSnapshot, patches: Record<string, Patch>, watchFields?: readonly string[], noticeField?: string,
  ): Promise<'applied' | PatchNotice['kind'] | undefined> {
    const fields = Object.keys(patches);
    const [first] = fields;
    if (first === undefined) return;
    return writePatch(snapshot, patches, noticeField ?? first, watchFields ?? fields);
  }

  async function writePatch(
    snapshot: SectionSnapshot, patches: Record<string, Patch>, field: string, watchFields?: readonly string[],
  ): Promise<'applied' | PatchNotice['kind'] | undefined> {
    const { section } = snapshot;
    if (closed || current.connection !== 'connected' || current.pending) return;
    const latest = current.snapshots[section];
    if (!latest || (latest !== snapshot &&
        (!watchFields || !canRebaseFields(snapshot, latest, watchFields)))) {
      update({ notice: { section, field, kind: 'stale' } });
      return 'stale';
    }
    const requestedGeneration = generation;
    const sameConnection = () => !closed && generation === requestedGeneration;
    let reread = false;
    update({ pending: section, notice: undefined });
    try {
      const confirmed = await invoke<SectionSnapshot>('section_patch', {
        params: {
          section, expected_revision: latest.revision, connection_epoch: latest.connection_epoch,
          patches,
        },
      });
      if (sameConnection()) accept(confirmed);
      return 'applied';
    } catch (error) {
      if (closed) return;
      const { error_code: code, details } = rpcError(error);
      const outcome = details?.write_outcome;
      if (outcome === 'not_dispatched' || outcome === 'uncertain' ||
          (code !== 'revision_conflict' && (!code || !rejections.has(code)))) {
        const kind = outcome === 'not_dispatched' ? outcome : 'uncertain';
        if (sameConnection()) disconnect();
        update({ notice: { section, field, kind } });
        // A resync from a newer epoch may already have supplied the read-back.
        reread = current.connection !== 'connected';
        return kind;
      }
      const kind = code === 'revision_conflict' ? 'stale' : 'rejected';
      const errorField = typeof details?.field === 'string' ? details.field : undefined;
      update({ notice: { section, field, kind, code, ...(errorField && { errorField }) } });
      if (sameConnection() &&
          (code === 'revision_conflict' || code === 'action_unavailable' || code === 'unauthorized_writer')) {
        const beforeRead = current.snapshots[section];
        try {
          const fresh = await invoke<SectionSnapshot>('section_get', { params: { section } });
          if (sameConnection()) accept(fresh, beforeRead);
        } catch {
          if (sameConnection()) disconnect();
        }
      }
      return kind;
    } finally {
      if (!closed) update({ pending: undefined });
      if (reread) {
        if (readingList) refreshAfterRead = true;
        else void refresh();
      }
    }
  }

  return {
    state: { subscribe: state.subscribe },
    refresh,
    patch,
    patchMany,
    dismissNotice: () => update({ notice: undefined }),
    close() {
      closed = true;
      listeners.splice(0).forEach((unlisten) => unlisten());
    },
  };
}

export type PatchSetting = ReturnType<typeof createSectionClient>['patch'];
export type PatchSettings = ReturnType<typeof createSectionClient>['patchMany'];
