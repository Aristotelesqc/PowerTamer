// Scenario-scoped helpers for the exploratory Cooling workspace: save fencing and calibration rollback keys.

export interface SnapshotWrite {
  readonly id: string;
  readonly snapshot: string;
  /** False when a newer save of the same scenario already completed, so this one must not move the baseline. */
  readonly current: boolean;
}

/**
 * Saves are tagged with the scenario they were started for and a sequence number. A completion that arrives after
 * a newer save of the same scenario has completed is reported as not current (reverse-order resolution).
 */
export function createSnapshotSaver(write: (key: string, value: string) => Promise<void>) {
  const started: Record<string, number> = {};
  const applied: Record<string, number> = {};
  return async function save(id: string, snapshot: string): Promise<SnapshotWrite> {
    const seq = (started[id] ?? 0) + 1;
    started[id] = seq;
    await write(`hardware.cooling.v2.${id}`, snapshot);
    const current = seq > (applied[id] ?? 0);
    if (current) applied[id] = seq;
    return { id, snapshot, current };
  };
}

/** Calibration rollback data is kept per scenario and control, never by control id alone. */
export function calibrationUndoKey(scenarioId: string, controlId: string): string {
  return `${scenarioId}\u0000${controlId}`;
}

/** Drops every rollback entry of one scenario (reset, discard, or replaced state). */
export function clearScenarioUndo<T>(undo: Record<string, T>, scenarioId: string): Record<string, T> {
  const prefix = `${scenarioId}\u0000`;
  return Object.fromEntries(Object.entries(undo).filter(([key]) => !key.startsWith(prefix)));
}
