import assert from 'node:assert/strict';
import { test } from 'node:test';
import { layOut, monitorLabels, readDiscovery } from '../src/views/monitors-layout.ts';
import { realSettingsSnapshots } from './fixtures/settings-snapshots.js';

const monitor = (index, name, desktop_mode) => ({
  resource_id: `monitor:${index}`, display_name: `\\\\.\\DISPLAY${index}`, edid_model_id: `EXA000${index}`,
  monitor_name: name, adapter_name: null, desktop_mode,
});

test('discovery states follow the core section', () => {
  assert.deepEqual(readDiscovery({ discovery: 'pending', monitors: null }), { state: 'pending' });
  assert.deepEqual(readDiscovery({ discovery: 'failed', discovery_error: 31 }), { state: 'failed', code: 31 });
  // An observed state without a list is not trusted as an empty machine.
  assert.deepEqual(readDiscovery({ discovery: 'observed', monitors: null }), { state: 'pending' });
  const observed = readDiscovery(realSettingsSnapshots().monitors.observed_context);
  assert.equal(observed.state, 'observed');
  assert.deepEqual(observed.monitors.map(({ monitor_name }) => monitor_name), ['Example 27', 'Example 24']);
});

test('malformed entries and modes are dropped, not drawn', () => {
  const { monitors } = readDiscovery({
    discovery: 'observed',
    monitors: [
      { resource_id: 'a', display_name: 'A', desktop_mode: { x: 0, y: 0, width: 0, height: 1080, refresh_hz: 60 } },
      { display_name: 'no id' },
      { resource_id: 'b', display_name: 'B', desktop_mode: { x: 1.5, y: 0, width: 1920, height: 1080 } },
    ],
  });
  assert.deepEqual(monitors.map(({ resource_id, desktop_mode }) => [resource_id, desktop_mode]), [['a', null], ['b', null]]);
  assert.deepEqual(layOut(monitors).tiles, []);
  assert.equal(layOut(monitors).unplaced.length, 2);
});

test('the layout keeps proportions and orders tiles left to right', () => {
  const layout = layOut([
    monitor(1, 'Wide', { x: 0, y: 0, width: 2560, height: 1440, refresh_hz: 144 }),
    monitor(2, 'Portrait', { x: -1080, y: -240, width: 1080, height: 1920, refresh_hz: 60 }),
  ]);
  assert.equal(layout.ratio, 3640 / 1920);
  assert.deepEqual(layout.tiles.map(({ monitor: { monitor_name: name }, left, top, width, height }) =>
    [name, +left.toFixed(2), +top.toFixed(2), +width.toFixed(2), +height.toFixed(2)]), [
    ['Portrait', 0, 0, 29.67, 100],
    ['Wide', 29.67, 12.5, 70.33, 75],
  ]);
});

test('identical monitors get numbers in layout order', () => {
  const mode = (x) => ({ x, y: 0, width: 1920, height: 1080, refresh_hz: 60 });
  const labels = monitorLabels([monitor(1, 'Same', mode(1920)), monitor(2, 'Same', mode(0)), monitor(3, null, mode(3840))]);
  assert.deepEqual([...labels.values()], ['Same (1)', 'Same (2)', 'EXA0003']);
  assert.equal(labels.get('monitor:2'), 'Same (1)');
});

test('rotation reads quarter turns and falls back to native', () => {
  const read = (rotation) => readDiscovery({
    discovery: 'observed',
    monitors: [{ resource_id: 'a', display_name: 'A', desktop_mode: { x: 0, y: 0, width: 1920, height: 1080, refresh_hz: 60, rotation } }],
  }).monitors[0].desktop_mode.rotation;
  assert.deepEqual([0, 90, 180, 270].map(read), [0, 90, 180, 270]);
  // Absent, off-grid, negative, fractional or non-numeric turns are native.
  assert.deepEqual([undefined, 45, -90, 360, 90.5, '90', null].map(read), [0, 0, 0, 0, 0, 0, 0]);
  const tiles = layOut(readDiscovery(realSettingsSnapshots().monitors.observed_context).monitors).tiles;
  assert.deepEqual(tiles.map(({ monitor: { monitor_name: name }, rotation }) => [name, rotation]), [['Example 24', 90], ['Example 27', 0]]);
});
