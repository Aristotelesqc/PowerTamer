import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createSectionClient } from '../src/section-client.ts';

function setting(value, source_revision = 0) {
  return { value, source_revision, source_profile_id: 'baseline', policy_layer: 'tier_policy', conflict_or_skip_reason: null };
}

function snapshot(section, revision, value, connection_epoch = 'first', values = {}) {
  return {
    section, revision, connection_epoch,
    capability: { scope: 'machine', write_role: 'authorized_writer', unavailable_reason: null, owner_hint: null },
    desired_settings: { profile_id: 'baseline', values: { enabled: setting(value, revision), ...values } },
  };
}

const settings = (revision, value, epoch) => snapshot('tiers', revision, value, epoch);
const thresholds = (revision, exit = 50, enter = 25, epoch = 'first') => snapshot('tiers', revision, false, epoch, {
  drowsy_exit_core_pct: setting(exit),
  drowsy_enter_core_pct: setting(enter),
});
const enable = { op: 'override', value: true };
const changeExit = { op: 'override', value: 55 };
const exitField = 'drowsy_exit_core_pct';
const exitDependencies = ['drowsy_enter_core_pct'];

function harness() {
  const requests = [];
  const events = new Map();
  const client = createSectionClient({
    invoke(command, args) {
      const pending = Promise.withResolvers();
      requests.push({ command, args, ...pending });
      return pending.promise;
    },
    async listen(name, callback) {
      events.set(name, callback);
      return () => events.delete(name);
    },
  });
  let state;
  const unsubscribe = client.state.subscribe((latest) => { state = latest; });
  const emit = (name, payload) => events.get(name)({ payload });
  return {
    ...client, requests, events,
    get current() { return state; },
    get tiers() { return state.snapshots.tiers; },
    change: (snapshot) => emit('section-changed', { payload: { snapshot } }),
    resync: (...sections) => emit('sections-resynced', { sections }),
    disconnect: () => emit('sections-resynced', null),
    close() {
      client.close();
      unsubscribe();
    },
  };
}

async function start(h, ...sections) {
  const refresh = h.refresh();
  await Promise.resolve();
  await Promise.resolve();
  const request = h.requests.at(-1);
  assert.equal(request.command, 'section_list');
  assert.deepEqual(request.args.params.sections, ['status', 'general', 'keepAwake', 'tiers']);
  assert.deepEqual([...h.events.keys()], ['sections-resynced', 'section-changed']);
  request.resolve({ sections });
  await refresh;
}

test('reads the initial list after subscribing, then accepts only newer section snapshots', async () => {
  const h = harness();
  const initial = settings(4, false);
  await start(h, initial, snapshot('status', 1));
  assert.equal(h.current.connection, 'connected');
  const latest = settings(6, true);
  h.change(latest);
  h.change(settings(5, false));
  h.change(settings(6, false));
  assert.equal(h.tiers, latest);
  assert.equal(h.current.snapshots.status.revision, 1);
  h.close();
  assert.equal(h.events.size, 0);
});

test('resync replaces all entries and permits a restarted core to reuse revisions', async () => {
  const h = harness();
  await start(h, settings(12, true), snapshot('status', 6));
  const baseline = settings(1, false, 'second');
  h.resync(baseline);
  h.change(settings(13, true));
  assert.deepEqual(h.current.snapshots, { tiers: baseline });
  h.close();
});

test('a list response cannot overwrite the resync and a following section event', async () => {
  const h = harness();
  const refresh = h.refresh();
  await Promise.resolve();
  await Promise.resolve();
  h.resync(settings(1, false));
  h.change(settings(2, true));
  h.requests[0].resolve({ sections: [settings(1, false)] });
  await refresh;
  assert.equal(h.tiers.revision, 2);
  h.resync(settings(1, false));
  assert.equal(h.tiers.revision, 2);
  h.close();
});

test('patch sends the displayed revision and only changes the cached value on confirmation', async () => {
  const h = harness();
  const initial = settings(3, false);
  await start(h, initial);
  const patch = h.patch(initial, 'enabled', enable);
  const call = h.requests.at(-1);
  assert.equal(call.command, 'section_patch');
  assert.deepEqual(call.args, { params: {
    section: 'tiers', expected_revision: 3, connection_epoch: 'first', patches: { enabled: enable },
  } });
  assert.equal(h.tiers, initial);
  assert.equal(h.current.pending, 'tiers');
  const confirmed = settings(4, true);
  call.resolve(confirmed);
  await patch;
  assert.equal(h.tiers, confirmed);
  assert.equal(h.current.pending, undefined);
  h.close();
});

test('a more recent change event wins over a delayed patch reply', async () => {
  const h = harness();
  const initial = settings(1, false);
  await start(h, initial);
  const patch = h.patch(initial, 'enabled', enable);
  const latest = settings(3, false);
  h.change(latest);
  h.requests.at(-1).resolve(settings(2, true));
  await patch;
  assert.equal(h.tiers, latest);
  h.close();
});

test('stale revision refreshes the section without replaying the patch', async () => {
  const h = harness();
  const initial = settings(1, false);
  await start(h, initial);
  const patch = h.patch(initial, 'enabled', enable);
  h.requests.at(-1).reject({ error_code: 'revision_conflict' });
  await Promise.resolve();
  const read = h.requests.at(-1);
  assert.equal(read.command, 'section_get');
  assert.deepEqual(read.args.params, { section: 'tiers' });
  assert.equal(h.tiers, initial);
  assert.equal(h.current.pending, 'tiers');
  const fresh = settings(2, false);
  read.resolve(fresh);
  await patch;
  assert.equal(h.tiers, fresh);
  assert.equal(h.current.notice.kind, 'stale');
  assert.equal(h.requests.length, 3);
  h.close();
});

test('an edit made against an older displayed snapshot is declined before sending', async () => {
  const h = harness();
  const initial = settings(1, false);
  await start(h, initial);
  h.change(settings(2, false));
  await h.patch(initial, 'enabled', enable);
  assert.equal(h.requests.length, 1);
  assert.equal(h.current.notice.kind, 'stale');
  h.close();
});

test('a definitive rejection leaves only the confirmed value', async () => {
  const h = harness();
  const initial = settings(1, false);
  await start(h, initial);
  const patch = h.patch(initial, 'enabled', enable);
  h.requests.at(-1).reject({ error_code: 'invariant_violation' });
  await patch;
  assert.equal(h.tiers, initial);
  assert.deepEqual(h.current.notice, {
    section: 'tiers', field: 'enabled', kind: 'rejected', code: 'invariant_violation',
  });
  assert.equal(h.requests.length, 2);
  h.close();
});

test('patchMany sends all overrides in one write and accepts the confirmed batch', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  assert.equal(await h.patchMany(initial, {}), undefined);
  assert.equal(h.requests.length, 1);

  const patches = {
    [exitDependencies[0]]: { op: 'override', value: 35 },
    [exitField]: changeExit,
  };
  const attempt = h.patchMany(initial, patches);
  const write = h.requests.at(-1);
  assert.deepEqual(write.args.params, {
    section: 'tiers', expected_revision: 1, connection_epoch: 'first', patches,
  });
  assert.equal(h.tiers, initial);
  const confirmed = thresholds(2, 55, 35);
  write.resolve(confirmed);
  assert.equal(await attempt, 'applied');
  assert.equal(h.tiers, confirmed);
  assert.deepEqual(h.requests.map(({ command }) => command), ['section_list', 'section_patch']);
  h.close();
});

test('patchMany declines a stale draft when an explicitly watched field changes', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  h.change(thresholds(2, 50, 30));
  assert.equal(await h.patchMany(initial, { [exitField]: changeExit }, [exitField, ...exitDependencies], 'drowsy_dwell_sec'),
    'stale');
  assert.deepEqual(h.current.notice, { section: 'tiers', field: 'drowsy_dwell_sec', kind: 'stale' });
  assert.equal(h.requests.length, 1);
  h.close();
});

test('patchMany defaults to watching patched fields and rebases an unrelated revision', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  h.change(thresholds(2));
  const attempt = h.patchMany(initial, { [exitField]: changeExit });
  assert.equal(h.requests.at(-1).args.params.expected_revision, 2);
  h.requests.at(-1).resolve(thresholds(3, 55));
  assert.equal(await attempt, 'applied');
  assert.equal(await h.patchMany(initial, { [exitField]: changeExit }), 'stale');
  assert.equal(h.current.notice.field, exitField);
  assert.equal(h.requests.length, 2);
  h.close();
});

test('patchMany reads back an uncertain batch without replaying it', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  const attempt = h.patchMany(initial, {
    [exitDependencies[0]]: { op: 'override', value: 35 },
    [exitField]: changeExit,
  }, undefined, 'drowsy_dwell_sec');
  h.requests.at(-1).reject({ details: { write_outcome: 'uncertain' } });
  assert.equal(await attempt, 'uncertain');
  assert.equal(h.tiers, undefined);

  const confirmed = thresholds(1, 55, 35, 'second');
  h.requests.at(-1).resolve({ sections: [confirmed] });
  await Promise.resolve();
  assert.equal(h.tiers, confirmed);
  assert.deepEqual(h.current.notice, { section: 'tiers', field: 'drowsy_dwell_sec', kind: 'uncertain' });
  assert.deepEqual(h.requests.map(({ command }) => command), ['section_list', 'section_patch', 'section_list']);
  h.close();
});

test('patchMany keeps the rejected field with a definitive validation notice', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  const attempt = h.patchMany(initial, { [exitField]: changeExit }, undefined, 'drowsy_dwell_sec');
  h.requests.at(-1).reject({ error_code: 'invariant_violation', details: { field: exitField } });
  assert.equal(await attempt, 'rejected');
  assert.deepEqual(h.current.notice, {
    section: 'tiers', field: 'drowsy_dwell_sec', kind: 'rejected', code: 'invariant_violation', errorField: exitField,
  });
  assert.equal(h.tiers, initial);
  h.close();
});

test('an authorization rejection can refresh capability at the same revision', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  const attempt = h.patch(initial, exitField, changeExit, exitDependencies);
  h.requests.at(-1).reject({ error_code: 'unauthorized_writer' });
  await Promise.resolve();
  const yielded = { ...initial, capability: { ...initial.capability, write_role: 'read_only_yielding' } };
  h.requests.at(-1).resolve(yielded);
  assert.equal(await attempt, 'rejected');
  assert.equal(h.tiers, yielded);
  assert.equal(await h.patch(initial, exitField, changeExit, exitDependencies), 'stale');
  assert.equal(h.requests.length, 3);
  h.close();
});

test('an uncertain patch re-reads the actual value without replaying the write', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  const patch = h.patch(initial, exitField, changeExit, exitDependencies);
  h.disconnect();
  h.requests.at(-1).reject({ error_code: 'degraded', details: { write_outcome: 'uncertain' } });
  assert.equal(await patch, 'uncertain');
  assert.equal(h.current.connection, 'loading');
  assert.equal(h.tiers, undefined);
  assert.equal(h.current.notice.kind, 'uncertain');
  await h.patch(initial, exitField, changeExit, exitDependencies);
  assert.equal(h.requests.at(-1).command, 'section_list');
  h.requests.at(-1).resolve({ sections: [thresholds(1, 55, 25, 'second')] });
  await Promise.resolve();
  assert.equal(h.tiers.desired_settings.values[exitField].value, 55);
  assert.equal(h.current.notice.kind, 'uncertain');
  assert.deepEqual(h.requests.map(({ command }) => command), ['section_list', 'section_patch', 'section_list']);
  h.close();
});

test('a queued write reports not dispatched and a failed read leaves it visible on disconnect', async () => {
  const h = harness();
  const initial = settings(1, false);
  await start(h, initial);
  const patch = h.patch(initial, 'enabled', enable);
  h.requests.at(-1).reject({ error_code: 'degraded', details: { write_outcome: 'not_dispatched' } });
  assert.equal(await patch, 'not_dispatched');
  assert.equal(h.requests.at(-1).command, 'section_list');
  h.requests.at(-1).reject({ error_code: 'degraded' });
  await Promise.resolve();
  assert.equal(h.current.connection, 'disconnected');
  assert.equal(h.current.notice.kind, 'not_dispatched');
  h.close();
});

test('a disconnect during a patch invalidates any late response', async () => {
  const h = harness();
  const initial = settings(1, false);
  await start(h, initial);
  const patch = h.patch(initial, 'enabled', enable);
  h.disconnect();
  assert.equal(h.tiers, undefined);
  h.requests.at(-1).resolve(settings(2, true));
  await patch;
  assert.equal(h.current.connection, 'disconnected');
  assert.deepEqual(h.current.snapshots, {});
  h.close();
});

test('one deliberate Apply uses the latest revision when only another field changed', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  h.change(thresholds(2));
  assert.equal(h.requests.length, 1);
  const result = h.patch(initial, exitField, changeExit, exitDependencies);
  assert.deepEqual(h.requests.at(-1).args.params, {
    section: 'tiers', expected_revision: 2, connection_epoch: 'first', patches: { [exitField]: changeExit },
  });
  h.requests.at(-1).resolve(thresholds(3, 55));
  assert.equal(await result, 'applied');
  h.close();
});

test('a rejected revision requires a separate Apply after fresh evidence is read', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  const attempt = h.patch(initial, exitField, changeExit, exitDependencies);
  h.requests.at(-1).reject({ error_code: 'revision_conflict' });
  await Promise.resolve();
  h.requests.at(-1).resolve(thresholds(2));
  assert.equal(await attempt, 'stale');
  assert.deepEqual(h.requests.map(({ command }) => command), ['section_list', 'section_patch', 'section_get']);
  const resubmit = h.patch(initial, exitField, changeExit, exitDependencies);
  assert.equal(h.requests.at(-1).args.params.expected_revision, 2);
  h.requests.at(-1).resolve(thresholds(3, 55));
  assert.equal(await resubmit, 'applied');
  h.close();
});

for (const [name, latest] of [
  ['the edited value changes', thresholds(2, 60)],
  ['the paired threshold changes', thresholds(2, 50, 30)],
  ['the new connection reuses the revision', thresholds(1, 50, 25, 'second')],
  ['ownership changes', {
    ...thresholds(2),
    capability: { ...thresholds(2).capability, write_role: 'read_only_yielding', owner_hint: 'external_owner' },
  }],
]) {
  test(`a draft is declined when ${name}`, async () => {
    const h = harness();
    const initial = thresholds(1);
    await start(h, initial);
    if (latest.connection_epoch === initial.connection_epoch) h.change(latest);
    else h.resync(latest);
    assert.equal(await h.patch(initial, exitField, changeExit, exitDependencies), 'stale');
    assert.equal(h.requests.length, 1);
    h.close();
  });
}

test('an idle disconnect clears snapshots and ignores section changes until reconnect', async () => {
  const h = harness();
  await start(h, settings(2, true));
  h.disconnect();
  h.change(settings(3, false));
  assert.equal(h.current.connection, 'disconnected');
  assert.equal(h.tiers, undefined);
  assert.equal(h.current.notice, undefined);
  await start(h, settings(1, false));
  assert.equal(h.current.connection, 'connected');
  assert.equal(h.tiers.revision, 1);
  h.close();
});

test('a failed initial read leaves the client disconnected and can be retried', async () => {
  const h = harness();
  const refresh = h.refresh();
  await Promise.resolve();
  await Promise.resolve();
  h.requests[0].reject({ error_code: 'degraded', details: { unavailable_reason: 'pipe_unavailable' } });
  await refresh;
  assert.equal(h.current.connection, 'disconnected');
  await start(h, settings(1, false));
  assert.equal(h.current.connection, 'connected');
  h.close();
});
