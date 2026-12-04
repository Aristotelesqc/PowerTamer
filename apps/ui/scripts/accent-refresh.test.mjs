import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createShellReader } from '../src/accent-refresh.ts';

const ramp = {
  accent: '#110000', light1: '#220000', light2: '#330000',
  light3: '#440000', dark1: '#0a0000', dark2: '#090000',
};
const newRamp = { ...ramp, accent: '#120000' };
const state = (accent) => ({ accent, language: 'en', mica: false });

function shellReader() {
  const requests = [];
  const applied = [];
  const read = createShellReader(() => {
    const pending = Promise.withResolvers();
    requests.push(pending);
    return pending.promise;
  }, (accent) => applied.push(accent));
  return { read, requests, applied };
}

test('an older response cannot overwrite a newer applied ramp', async () => {
  const { read, requests, applied } = shellReader();
  const first = read();
  const second = read();
  requests[1].resolve(state(newRamp));
  await second;
  requests[0].resolve(state(ramp));
  assert.deepEqual(await first, state(ramp));
  assert.deepEqual(applied, [newRamp]);
});

for (const outcome of ['empty', 'failed']) {
  test(`a newer ${outcome} read preserves the last good ramp and allows an older pending success`, async () => {
    const { read, requests, applied } = shellReader();
    const first = read();
    requests[0].resolve(state(ramp));
    await first;

    const second = read();
    const third = read();
    if (outcome === 'empty') {
      requests[2].resolve(state(null));
      await third;
    } else {
      requests[2].reject(new Error('read failed'));
      await assert.rejects(third, /read failed/);
    }
    assert.deepEqual(applied, [ramp]);

    requests[1].resolve(state(newRamp));
    await second;
    assert.deepEqual(applied, [ramp, newRamp]);
    assert.equal(requests.length, 3);
  });
}
