import assert from 'node:assert/strict';
import { test } from 'node:test';
import { betterResolution, higherRefresh, readFacts } from '../src/views/monitor-facts.ts';
import { readDiscovery } from '../src/views/monitors-layout.ts';
import { realSettingsSnapshots } from './fixtures/settings-snapshots.js';

const fact = (value, status = 'reported') => ({ value, status, source: 'ccd' });
const absent = { value: null, status: 'absent', source: null };

test('the facts of the core section reach the page', () => {
  const { monitors: [hdr, sdr] } = readDiscovery(realSettingsSnapshots().monitors.observed_context);
  assert.deepEqual([hdr.facts.hdr, hdr.facts.connection, hdr.facts.bits_per_color, hdr.facts.peak_nits],
    ['on', 'displayport', 10, 603]);
  assert.deepEqual(hdr.facts.manufactured, { year: 2025, week: 14, model_year: false });
  assert.deepEqual([sdr.facts.hdr, sdr.facts.manufactured.week], ['unsupported', null]);
  // A Windows default does not describe the monitor.
  assert.equal(sdr.facts.peak_nits, null);
});

test('facts that are not read yet, absent, default or malformed are unknown', () => {
  assert.equal(readFacts(null), null);
  assert.equal(readFacts(undefined), null);
  const nothing = {
    connection: null, hdr: null, bits_per_color: null, peak_nits: null, manufactured: null, preferred_mode: null, listed_modes: [],
  };
  assert.deepEqual(readFacts({}), nothing);
  assert.deepEqual(readFacts({ connection: absent, color_mode: absent, bits_per_color: absent, listed_modes: absent }), nothing);
  assert.deepEqual(readFacts({ bits_per_color: fact(8, 'default'), luminance_nits: fact({ max: 270 }, 'default') }), nothing);
  assert.deepEqual(readFacts({ luminance_nits: fact({ max: 0.4 }) }), nothing);
  assert.deepEqual(readFacts({
    connection: fact('future_port'), bits_per_color: fact('8'), luminance_nits: fact(null), manufacture_date: fact({ year: 0 }),
    listed_modes: fact({ preferred: { width: 0, height: 1080 }, modes: [null, { width: 1920 }] }), color_mode: fact('future'),
  }), nothing);
});

test('HDR says only what the source can tell', () => {
  const hdr = (color_mode, hdr_supported = absent) => readFacts({ color_mode, hdr_supported }).hdr;
  assert.equal(hdr(fact('hdr'), fact(true)), 'on');
  assert.equal(hdr(fact('sdr'), fact(true)), 'available');
  assert.equal(hdr(fact('sdr'), fact(false)), 'unsupported');
  // Before Windows 11 24H2, "advanced colour" can also mean wide colour.
  assert.equal(hdr(fact('sdr'), fact(true, 'estimated')), 'off');
  assert.equal(hdr(fact('wide_color')), 'off');
  assert.equal(hdr(absent), null);
});

test('a better mode is named only when it is not in use', () => {
  const facts = readFacts({ listed_modes: fact({
    preferred: { width: 2560, height: 1440, refresh_hz: 60 },
    modes: [
      { width: 2560, height: 1440, refresh_hz: 143.97 }, { width: 2560, height: 1440, refresh_hz: 60 },
      { width: 1920, height: 1080, refresh_hz: 59.94 }, { width: 1280, height: 720, refresh_hz: null },
    ],
  }) });
  const mode = (width, height, refresh_hz, rotation = 0) => ({ width, height, refresh_hz, rotation });
  assert.equal(betterResolution(facts, mode(2560, 1440, 144)), undefined);
  assert.deepEqual(betterResolution(facts, mode(1920, 1080, 60)), { width: 2560, height: 1440 });
  // Never a step down, for a monitor that recommends less than what is in use.
  assert.equal(betterResolution(facts, mode(3840, 2160, 60)), undefined);
  assert.equal(higherRefresh(facts, mode(2560, 1440, 60)), 144);
  assert.equal(higherRefresh(facts, mode(2560, 1440, 144)), undefined);
  // The same rate, written 59.94 Hz by the monitor and 59 or 60 Hz by Windows.
  assert.equal(higherRefresh(facts, mode(1920, 1080, 59)), undefined);
  assert.equal(higherRefresh(facts, mode(1280, 720, 60)), undefined);
  assert.equal(higherRefresh(facts, mode(2560, 1440, null)), undefined);
  // A turned monitor lists its modes in the native orientation, and the page speaks of the desktop.
  assert.equal(betterResolution(facts, mode(1440, 2560, 144, 90)), undefined);
  assert.deepEqual(betterResolution(facts, mode(1080, 1920, 60, 270)), { width: 1440, height: 2560 });
  assert.equal(higherRefresh(facts, mode(1440, 2560, 60, 90)), 144);
});
