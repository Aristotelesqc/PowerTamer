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
  sensorUsers,
  stepCoolingSimulation,
} from '../src/views/exploration/hardware/cooling-model.ts';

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
