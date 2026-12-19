// Characterization tests of the exploratory Cooling mock model (src/views/exploration/hardware/cooling-model.ts).
// They pin what the prototype does today so graphical exploration can change it on purpose. They are NOT
// normative for the future Rust engine: ADR 0015 is the norm. See fixtures/cooling-prototype/README.md.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  applySensorPatch,
  createDefaultCoolingState,
  curveUsers,
  evaluateCooling,
  parseCoolingState,
  sensorUsers,
  stepCoolingSimulation,
} from '../src/views/exploration/hardware/cooling-model.ts';
import { calibrationUndoKey, clearScenarioUndo, createSnapshotSaver } from '../src/views/exploration/hardware/cooling-save.ts';

const dir = fileURLToPath(new URL('./fixtures/cooling-prototype/', import.meta.url));
const scenario = {
  cooling: { temperature: { state: 'fresh' }, fanSpeed: { state: 'fresh' }, control: 'available' },
};

const controlDefaults = {
  enabled: true, curveId: null, manualMode: false, manualPercent: 40, calibrated: true,
  stepUpPctPerSec: 8, stepDownPctPerSec: 4, startPct: 25, stopPct: 15, offsetPct: 0,
  minPct: 20, maxPct: 100, maxRpm: 2000, currentPct: 0,
};

function build(setup) {
  const state = createDefaultCoolingState('simple');
  state.temps = { cpu: 40, gpu: 40, board: 30, psu: 30, ...setup.temps };
  state.sensors = setup.sensors ?? [];
  state.curves = setup.curves ?? [];
  state.controls = (setup.controls ?? []).map((control) => ({ ...controlDefaults, ...control }));
  state.tick = setup.tick ?? 0;
  return state;
}

function apply(state, step) {
  if (step.op === 'temps') Object.assign(state.temps, step.temps);
  else if (step.op === 'patch-sensor') applySensorPatch(state, step.id, step.patch);
  else if (step.op === 'step') for (let i = 0; i < (step.count ?? 1); i += 1) stepCoolingSimulation(state, scenario, 1);
  else throw new Error(`unknown fixture step ${step.op}`);
}

function lookup(evaluated, path, state) {
  const [kind, id, field] = path.split('.');
  if (kind === 'users') return (id === 'sensor' ? sensorUsers : curveUsers)(state, path.split('.')[2]).join(',');
  if (kind === 'sensor') {
    const reading = evaluated.sensorReadings.get(id);
    return field === 'state' ? reading?.state : reading && 'value' in reading ? reading.value : null;
  }
  if (kind === 'curve') return evaluated.curveOutputs.get(id)?.percent ?? null;
  if (kind === 'control') return evaluated.controlOutputs.get(id)?.[field] ?? null;
  throw new Error(`unknown fixture path ${path}`);
}

for (const file of readdirSync(dir).filter((name) => name.endsWith('.json')).sort()) {
  const suite = JSON.parse(readFileSync(join(dir, file), 'utf8'));
  for (const fixture of suite.cases) {
    test(`${suite.suite}: ${fixture.id}`, () => {
      const state = build(fixture.setup);
      for (const checkpoint of fixture.checkpoints) {
        for (const step of checkpoint.steps ?? []) apply(state, step);
        const evaluated = evaluateCooling(state, scenario);
        for (const [path, expected] of Object.entries(checkpoint.expect)) {
          const actual = lookup(evaluated, path, state);
          if (typeof expected === 'number') {
            assert.ok(actual !== null && Math.abs(actual - expected) <= 0.05,
              `${fixture.id} ${checkpoint.label ?? ''} ${path}: expected ${expected}, got ${actual}`);
          } else {
            assert.equal(actual, expected, `${fixture.id} ${checkpoint.label ?? ''} ${path}`);
          }
        }
      }
    });
  }
}

test('a save stays bound to the scenario it started for and out-of-order completions are fenced', async () => {
  const pending = [];
  const keys = [];
  const save = createSnapshotSaver((key) => new Promise((resolve) => { keys.push(key); pending.push(resolve); }));
  const a1 = save('A', 'a-1');
  const a2 = save('A', 'a-2');
  const b = save('B', 'b-1');
  pending[2]();
  assert.deepEqual(await b, { id: 'B', snapshot: 'b-1', current: true });
  pending[1]();
  assert.deepEqual(await a2, { id: 'A', snapshot: 'a-2', current: true });
  pending[0]();
  assert.deepEqual(await a1, { id: 'A', snapshot: 'a-1', current: false });
  assert.deepEqual(keys, ['hardware.cooling.v2.A', 'hardware.cooling.v2.A', 'hardware.cooling.v2.B']);
});

test('calibration rollback data is scoped by scenario and control', () => {
  const entry = { startPct: 25, stopPct: 15, calibrated: false };
  let undo = {
    [calibrationUndoKey('simple', 'fan-1')]: entry,
    [calibrationUndoKey('rich', 'fan-1')]: entry,
  };
  assert.notEqual(calibrationUndoKey('simple', 'fan-1'), calibrationUndoKey('rich', 'fan-1'));
  assert.equal(calibrationUndoKey('rich', 'fan-2') in undo, false);
  undo = clearScenarioUndo(undo, 'simple');
  assert.equal(calibrationUndoKey('simple', 'fan-1') in undo, false);
  assert.equal(calibrationUndoKey('rich', 'fan-1') in undo, true);
});

test('a stored session with a malformed entry is not restored', () => {
  const good = build({
    sensors: [{ id: 's1', kind: 'mix', mode: 'max', topN: 1, sourceIds: ['cpu', 'gpu'] }],
    curves: [{ id: 'c1', kind: 'graph', sourceId: 's1', interpolation: 'linear', points: [{ temp: 30, speed: 20 }, { temp: 80, speed: 100 }] }],
    controls: [{ id: 'f1', curveId: 'c1' }],
  });
  assert.ok(parseCoolingState(JSON.stringify(good), 'simple'), 'a well-formed session is restored');
  const broken = [
    (state) => { state.sensors[0].kind = 'mystery'; },
    (state) => { delete state.sensors[0].id; },
    (state) => { state.sensors[0].sourceIds = 'cpu'; },
    (state) => { state.curves[0].points = [{ temp: 30, speed: 'fast' }]; },
    (state) => { state.curves[0].points = null; },
    (state) => { state.controls[0].enabled = 'yes'; },
    (state) => { state.controls[0].maxRpm = null; },
    (state) => { state.controls.push(42); },
    (state) => { delete state.controls[0].currentPct; },
    (state) => { state.controls[0].minPct = 'x'; },
    (state) => { state.controls[0].manualMode = 1; },
    (state) => { state.temps.cpu = 'hot'; },
    (state) => { state.sensors[0].mode = 'bogus'; },
    (state) => { state.sensors[0].topN = null; },
    (state) => { state.sensors.push({ id: 's2', kind: 'time-avg', sourceId: 'cpu', windowSec: '5', history: [] }); },
    (state) => { state.sensors.push({ id: 's3', kind: 'aggregate', group: 'cores', sourceIds: [], spatial: 'average',
      selectTop: null, temporal: 'median', windowSec: 5, timeFirst: false, history: [] }); },
    (state) => { state.curves.push({ id: 'c2', kind: 'mix', mode: 'bogus', curveIds: ['c1'] }); },
  ];
  for (const breakIt of broken) {
    const state = JSON.parse(JSON.stringify(good));
    breakIt(state);
    assert.equal(parseCoolingState(JSON.stringify(state), 'simple'), null, breakIt.toString());
  }
});

test('a stored graph curve with one point is still restored', () => {
  const state = build({
    curves: [{ id: 'c1', kind: 'graph', sourceId: 'cpu', interpolation: 'linear', points: [{ temp: 50, speed: 60 }] }],
  });
  assert.equal(parseCoolingState(JSON.stringify(state), 'simple')?.curves[0].points.length, 1);
});

test('a stored legacy hottest-N aggregate is migrated', () => {
  const state = build({
    sensors: [{ id: 'a1', kind: 'aggregate', group: 'cores', sourceIds: [], spatial: 'top-n', topN: 2,
      temporal: 'max', windowSec: 5, timeFirst: false, history: [] }],
  });
  const restored = parseCoolingState(JSON.stringify(state), 'simple');
  assert.equal(restored?.sensors[0].spatial, 'average');
  assert.equal(restored?.sensors[0].selectTop, 2);
});

test('the default session survives a save and restore', () => {
  for (const id of ['simple', 'desktop', 'laptop']) {
    const state = createDefaultCoolingState(id);
    assert.ok(parseCoolingState(JSON.stringify(state), id), id);
  }
});
