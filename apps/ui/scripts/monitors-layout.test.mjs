import assert from 'node:assert/strict';
import { test } from 'node:test';
import { canAdjustPlacement, layOut, monitorLabels, readDiscovery } from '../src/views/monitors-layout.ts';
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

const sized = (index, name, mode, width, height) => ({ ...monitor(index, name, mode), physical_size_mm: width ? { width, height } : null });
const mode = (x, y, width, height, rotation = 0) => ({ x, y, width, height, refresh_hz: 60, rotation });
/** Tile rectangles by name, in the unit of the box (height 1), or in millimetres when a reference tile and its width are given. */
function rectangles(layout, reference, referenceMm) {
  const unit = new Map(layout.tiles.map(({ monitor: { monitor_name: name }, left, top, width, height }) => [name, {
    x: left / 100 * layout.ratio, y: top / 100, width: width / 100 * layout.ratio, height: height / 100,
  }]));
  const factor = reference ? referenceMm / unit.get(reference).width : 1;
  return new Map([...unit].map(([name, box]) => [name, Object.fromEntries(Object.entries(box).map(([key, value]) => [key, value * factor]))]));
}
const near = (actual, expected, message) => assert.ok(Math.abs(actual - expected) < 1e-6, `${message}: ${actual} vs ${expected}`);
const apart = (layout) => {
  const boxes = [...rectangles(layout).values()];
  return boxes.every((a, i) => boxes.slice(i + 1).every((b) =>
    a.x >= b.x + b.width - 1e-9 || b.x >= a.x + a.width - 1e-9 || a.y >= b.y + b.height - 1e-9 || b.y >= a.y + a.height - 1e-9));
};

test('two equal panels at different resolutions are the same size at real size and not in Windows', () => {
  const pair = [
    sized(1, 'QHD', mode(0, 0, 2560, 1440), 597, 336),
    sized(2, 'UHD', mode(2560, 0, 3840, 2160), 597, 336),
  ];
  const physical = rectangles(layOut(pair, { scale: 'physical' }));
  near(physical.get('QHD').width, physical.get('UHD').width, 'widths');
  near(physical.get('QHD').height, physical.get('UHD').height, 'heights');
  near(physical.get('QHD').y, physical.get('UHD').y, 'tops');
  const windows = rectangles(layOut(pair, { scale: 'windows' }));
  assert.ok(windows.get('UHD').width > windows.get('QHD').width * 1.4);
  assert.deepEqual(layOut(pair, { scale: 'windows' }), layOut(pair));
});

test('only offer a reference point when the drawing changes', () => {
  const main = sized(1, 'Main', mode(0, 0, 1920, 1080), 527, 296);
  const side = (y) => sized(2, 'Side', mode(1920, y, 1280, 720), 480, 270);
  assert.equal(canAdjustPlacement([]), false);
  assert.equal(canAdjustPlacement([main]), false);
  for (const y of [0, 180, 360]) assert.equal(canAdjustPlacement([main, side(y)]), false);
  assert.equal(canAdjustPlacement([main, side(90)]), true);
  assert.equal(canAdjustPlacement([main, sized(3, 'Stacked', mode(100, 1080, 1280, 720), 480, 270)]), true);
});

test('exact alignments in Windows are kept at real size, whatever the anchor', () => {
  const small = (anchor, y, height) => rectangles(layOut([
    sized(1, 'Main', mode(0, 0, 1920, 1080), 527, 296),
    sized(2, 'Side', mode(1920, y, 1280, height), 300, 200),
  ], { scale: 'physical', anchor }), 'Main', 527);
  for (const anchor of ['start', 'center', 'end']) {
    const top = small(anchor, 0, 720);
    near(top.get('Side').y, top.get('Main').y, `top ${anchor}`);
    const bottom = small(anchor, 360, 720);
    near(bottom.get('Side').y + bottom.get('Side').height, bottom.get('Main').y + bottom.get('Main').height, `bottom ${anchor}`);
    const centre = small(anchor, 180, 720);
    near(centre.get('Side').y + centre.get('Side').height / 2, centre.get('Main').y + centre.get('Main').height / 2, `centre ${anchor}`);
  }
});

test('without an exact alignment the anchor decides the offset, in millimetres of the placed monitor', () => {
  const place = (anchor) => {
    const layout = layOut([
      sized(1, 'Main', mode(0, 0, 1920, 1080), 527, 296),
      sized(2, 'Side', mode(1920, 200, 1280, 540), 300, 150),
    ], { scale: 'physical', anchor });
    const { Main, Side } = Object.fromEntries(rectangles(layout, 'Main', 527));
    return { offset: Side.y - Main.y, bottom: Side.y + Side.height - (Main.y + Main.height), centre: Side.y + Side.height / 2 - (Main.y + Main.height / 2) };
  };
  const perPixel = 527 / 1920;
  near(place('start').offset, 200 * perPixel, 'start keeps the top offset');
  near(place('end').bottom, (740 - 1080) * perPixel, 'end keeps the bottom offset');
  near(place('center').centre, (470 - 540) * perPixel, 'center keeps the centre offset');
});

test('a monitor to the left or stacked is placed on the same side as in Windows', () => {
  const stacked = rectangles(layOut([
    sized(1, 'Main', mode(0, 0, 1920, 1080), 527, 296),
    sized(2, 'Above', mode(100, -600, 1280, 600), 350, 160),
    sized(3, 'Left', mode(-1000, 0, 1000, 1080), 270, 296),
  ], { scale: 'physical', anchor: 'start' }), 'Main', 527);
  const main = stacked.get('Main');
  near(stacked.get('Above').y + stacked.get('Above').height, main.y, 'above touches the top');
  near(stacked.get('Left').x + stacked.get('Left').width, main.x, 'left touches the left edge');
  near(stacked.get('Above').x - main.x, 100 * (527 / 1920), 'start keeps the left offset of stacked monitors');
});

test('a monitor turned a quarter uses its swapped millimetres', () => {
  for (const rotation of [90, 270]) {
    const [tile] = layOut([sized(1, 'Turned', mode(0, 0, 1080, 1920, rotation), 597, 336)], { scale: 'physical' }).tiles;
    assert.equal(tile.rotation, rotation);
    near(layOut([sized(1, 'Turned', mode(0, 0, 1080, 1920, rotation), 597, 336)], { scale: 'physical' }).ratio, 336 / 597, 'ratio');
  }
  const pair = rectangles(layOut([
    sized(1, 'Main', mode(0, 0, 2560, 1440), 597, 336),
    sized(2, 'Portrait', mode(-1080, 0, 1080, 1920, 90), 597, 336),
  ], { scale: 'physical' }), 'Main', 597);
  near(pair.get('Portrait').width / pair.get('Portrait').height, 336 / 597, 'portrait proportions');
});

test('a missing physical size uses the median millimetres per pixel of the others, or one', () => {
  const pair = rectangles(layOut([
    sized(1, 'Known', mode(0, 0, 2560, 1440), 597, 336),
    sized(2, 'Unknown', mode(2560, 0, 1920, 1080), 0),
  ], { scale: 'physical' }));
  near(pair.get('Unknown').width / pair.get('Known').width, 1920 / 2560, 'same density as the known monitor');
  near(pair.get('Unknown').height / pair.get('Known').height, 1080 * (597 / 2560) / 336, 'heights follow the same density');
  const none = layOut([sized(1, 'A', mode(0, 0, 1920, 1080), 0), sized(2, 'B', mode(1920, 0, 1280, 720), 0)], { scale: 'physical' });
  assert.deepEqual(none.tiles.map(({ width }) => +width.toFixed(6)), [+(1920 / 3200 * 100).toFixed(6), +(1280 / 3200 * 100).toFixed(6)]);
  // Malformed sizes read as missing.
  const read = readDiscovery({ discovery: 'observed', monitors: [
    { resource_id: 'a', display_name: 'A', physical_size_mm: { width: 0, height: 10 } },
    { resource_id: 'b', display_name: 'B', physical_size_mm: { width: '5', height: 10 } },
    { resource_id: 'c', display_name: 'C', physical_size_mm: { width: 5, height: 10 } },
  ] }).monitors.map(({ physical_size_mm }) => physical_size_mm);
  assert.deepEqual(read, [null, null, { width: 5, height: 10 }]);
});

test('placed monitors never overlap and unconnected ones keep their pixel offset', () => {
  const crowded = [
    sized(1, 'Main', mode(0, 0, 1920, 1080), 527, 296),
    sized(2, 'Wide', mode(1920, 0, 3440, 1440), 800, 335),
    sized(3, 'Tall', mode(1920, 1440, 1080, 1920, 90), 597, 336),
    sized(4, 'Under', mode(0, 1080, 1920, 1080), 700, 400),
    sized(5, 'Far', mode(8000, 5000, 1920, 1080), 527, 296),
  ];
  for (const anchor of ['start', 'center', 'end']) {
    const layout = layOut(crowded, { scale: 'physical', anchor });
    assert.equal(layout.tiles.length, 5);
    assert.ok(apart(layout), `no overlap with ${anchor}`);
  }
  const rects = rectangles(layOut(crowded, { scale: 'physical' }), 'Main', 527);
  const median = [527 / 1920, 800 / 3440, 336 / 1080, 700 / 1920, 527 / 1920].sort((a, b) => a - b)[2];
  near(rects.get('Far').x - rects.get('Main').x, 8000 * median, 'far x');
  near(rects.get('Far').y - rects.get('Main').y, 5000 * median, 'far y');
  // The tiles are ordered left to right of the final drawing.
  const order = layOut(crowded, { scale: 'physical' }).tiles.map(({ left }) => left);
  assert.deepEqual(order, [...order].sort((a, b) => a - b));
});
