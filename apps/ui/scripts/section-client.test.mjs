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
  assert.deepEqual(request.args.params.sections, ['status', 'general', 'keepAwake', 'tiers', 'monitors', 'lighting']);
  assert.deepEqual([...h.events.keys()], ['sections-resynced', 'section-changed']);
  request.resolve({ sections });
  await refresh;
}

test('an update action refused after confirmation retains the core reason', async () => {
  const h = harness();
  const general = snapshot('general', 3);
  await start(h, general);
  const target = { label: 'v1.2.0', channel: 'stable', version: '1.2.0' };
  const result = h.action(general, 'updates.install_and_restart', { target });
  const request = h.requests.at(-1);
  assert.equal(request.command, 'section_action');
  assert.deepEqual(request.args.params.params, { target });
  request.reject({ error_code: 'action_unavailable', details: { unavailable_reason: 'update_other_session_active' } });
  assert.equal(await result, 'rejected');
  assert.equal(h.current.notice.reason, 'update_other_session_active');
  h.close();
});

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
  assert.equal(await patch, 'applied');
  assert.equal(h.tiers, latest);
  h.close();
});

test('a typed revision conflict refreshes the section without replaying the patch', async () => {
  const h = harness();
  const initial = settings(1, false);
  await start(h, initial);
  const patch = h.patch(initial, 'enabled', enable);
  h.requests.at(-1).reject({
    error_code: 'revision_conflict', details: { write_outcome: 'not_persisted', current_revision: 2 },
  });
  await Promise.resolve();
  const read = h.requests.at(-1);
  assert.equal(read.command, 'section_get');
  assert.deepEqual(read.args.params, { section: 'tiers' });
  assert.equal(h.tiers, initial);
  assert.equal(h.current.pending, 'tiers');
  const fresh = settings(2, false);
  read.resolve(fresh);
  assert.equal(await patch, 'not_persisted');
  assert.equal(h.tiers, fresh);
  assert.equal(h.current.notice.kind, 'not_persisted');
  assert.equal(h.current.notice.code, 'revision_conflict');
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

for (const outcome of ['uncertain', 'persisted_apply_failed']) {
  test(`patchMany reads back ${outcome} on the healthy connection without replay`, async () => {
    const h = harness();
    const initial = thresholds(1);
    await start(h, initial);
    const attempt = h.patchMany(initial, {
      [exitDependencies[0]]: { op: 'override', value: 35 },
      [exitField]: changeExit,
    }, undefined, 'drowsy_dwell_sec');
    h.requests.at(-1).reject({ error_code: 'invariant_violation', details: { write_outcome: outcome, field: exitField } });
    await Promise.resolve();
    assert.equal(h.tiers, initial);
    assert.equal(h.requests.at(-1).command, 'section_get');
    const confirmed = thresholds(2, 55, 35);
    h.requests.at(-1).resolve(confirmed);
    assert.equal(await attempt, outcome);
    assert.equal(h.current.connection, 'connected');
    assert.equal(h.tiers, confirmed);
    assert.deepEqual(h.current.notice, {
      section: 'tiers', field: 'drowsy_dwell_sec', kind: outcome, code: 'invariant_violation',
      errorField: exitField, readback: confirmed,
    });
    assert.deepEqual(h.requests.map(({ command }) => command), ['section_list', 'section_patch', 'section_get']);
    h.close();
  });
}

test('patchMany keeps the newer event when a batch reply arrives out of order', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  const write = h.patchMany(initial, {
    [exitDependencies[0]]: { op: 'override', value: 35 },
    [exitField]: changeExit,
  });
  const latest = thresholds(3, 60, 35);
  h.change(latest);
  h.requests.at(-1).resolve(thresholds(2, 55, 35));
  assert.equal(await write, 'applied');
  h.change(thresholds(2, 55, 35));
  assert.equal(h.tiers, latest);
  h.close();
});

test('patchMany keeps the rejected field with a definitive validation notice', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  const attempt = h.patchMany(initial, {
    [exitDependencies[0]]: { op: 'override', value: 35 }, [exitField]: changeExit,
  }, undefined, 'drowsy_dwell_sec');
  h.requests.at(-1).reject({
    error_code: 'invariant_violation', details: { write_outcome: 'not_persisted', field: exitField },
  });
  assert.equal(await attempt, 'not_persisted');
  assert.deepEqual(h.current.notice, {
    section: 'tiers', field: 'drowsy_dwell_sec', kind: 'not_persisted', code: 'invariant_violation', errorField: exitField,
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

test('an interrupted pipe write reconnects with cached values and never replays', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  const patch = h.patch(initial, exitField, changeExit, exitDependencies);
  h.disconnect();
  h.requests.at(-1).reject({
    error_code: 'degraded', details: { write_outcome: 'uncertain', unavailable_reason: 'pipe_unavailable' },
  });
  assert.equal(await patch, 'uncertain');
  assert.equal(h.current.connection, 'loading');
  assert.equal(h.tiers, initial);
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

for (const [outcome, details, reason] of [
  ['not_dispatched', { unavailable_reason: 'pipe_unavailable' }, 'pipe_unavailable'],
  ['not_persisted', { reason: 'config_unreadable' }, 'config_unreadable'],
]) {
  test(`${outcome} with degraded retains the healthy baseline and reports the reason`, async () => {
    const h = harness();
    const initial = thresholds(1);
    const status = snapshot('status', 1);
    await start(h, initial, status);
    const result = h.patch(initial, exitField, changeExit, exitDependencies);
    h.requests.at(-1).reject({ error_code: 'degraded', details: { ...details, write_outcome: outcome } });
    assert.equal(await result, outcome);
    assert.equal(h.current.connection, 'connected');
    assert.equal(h.tiers, initial);
    assert.equal(h.current.snapshots.status, status);
    assert.equal(h.current.notice.reason, reason);
    assert.deepEqual(h.requests.map(({ command }) => command), ['section_list', 'section_patch']);
    h.close();
  });
}

for (const outcome of ['persisted_apply_failed', 'uncertain', undefined]) {
  test(`${outcome ?? 'untyped degraded'} reads the affected section on the healthy connection`, async () => {
    const h = harness();
    const initial = snapshot('keepAwake', 1, false);
    const status = snapshot('status', 1);
    await start(h, initial, status);
    const result = h.patch(initial, 'enabled', enable);
    const saved = {
      ...snapshot('keepAwake', 2, true),
      observed_context: { active: null, session_enabled: null, apply_pending: true },
    };
    const error = { error_code: 'degraded', details: { write_outcome: outcome } };
    if (outcome === 'persisted_apply_failed') h.change(saved);
    h.requests.at(-1).reject(error);
    await Promise.resolve();
    assert.equal(h.requests.at(-1).command, 'section_get');
    assert.equal(await h.patch(initial, 'enabled', enable), undefined);
    h.requests.at(-1).resolve(saved);
    assert.equal(await result, outcome ?? 'uncertain');
    assert.equal(h.current.connection, 'connected');
    assert.equal(h.current.snapshots.status, status);
    assert.equal(h.current.snapshots.keepAwake, saved);
    assert.equal(h.current.snapshots.keepAwake.observed_context.apply_pending, true);
    const live = {
      ...saved, revision: 3,
      observed_context: { active: true, session_enabled: true, apply_pending: false },
    };
    h.change(live);
    assert.equal(h.current.snapshots.keepAwake, live);
    assert.deepEqual(h.requests.map(({ command }) => command), ['section_list', 'section_patch', 'section_get']);
    h.close();
  });
}

test('a later event updates the live state after a successful reply', async () => {
  const h = harness();
  const initial = snapshot('keepAwake', 1, false);
  await start(h, initial);
  const result = h.patch(initial, 'enabled', enable);
  const confirmed = snapshot('keepAwake', 2, true);
  h.requests.at(-1).resolve(confirmed);
  assert.equal(await result, 'applied');
  h.change({ ...confirmed, observed_context: { active: false } });
  assert.equal(h.current.snapshots.keepAwake, confirmed);
  const updated = { ...confirmed, revision: 3, observed_context: { active: true } };
  h.change(updated);
  assert.equal(h.current.snapshots.keepAwake, updated);
  h.close();
});

test('a disconnect during a patch invalidates any late response', async () => {
  const h = harness();
  const initial = settings(1, false);
  await start(h, initial);
  const patch = h.patch(initial, 'enabled', enable);
  h.disconnect();
  assert.equal(h.tiers, initial);
  h.requests.at(-1).resolve(settings(2, true));
  assert.equal(await patch, undefined);
  assert.equal(h.current.connection, 'disconnected');
  assert.deepEqual(h.current.snapshots, { tiers: initial });
  h.close();
});

for (const rejects of [false, true]) {
  test(`an old epoch's late write ${rejects ? 'error' : 'success'} cannot change drafts or notices`, async () => {
    const h = harness();
    const initial = thresholds(1);
    await start(h, initial);
    const write = h.patchMany(initial, { [exitField]: changeExit }, [exitField, ...exitDependencies]);
    const request = h.requests.at(-1);
    const baseline = thresholds(1, 60, 25, 'second');
    h.resync(baseline);
    if (rejects) request.reject({ error_code: 'degraded', details: { write_outcome: 'persisted_apply_failed' } });
    else request.resolve(thresholds(2, 55));
    assert.equal(await write, undefined);
    assert.equal(h.current.notice, undefined);
    assert.equal(h.tiers, baseline);
    assert.equal(h.requests.length, 2);
    h.close();
  });
}

test('a late read-back cannot return an outcome for a newer epoch', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  const write = h.patch(initial, exitField, changeExit, exitDependencies);
  h.requests.at(-1).reject({ error_code: 'degraded', details: { write_outcome: 'uncertain' } });
  await Promise.resolve();
  const read = h.requests.at(-1);
  const baseline = thresholds(1, 50, 25, 'second');
  h.resync(baseline);
  read.resolve(thresholds(2, 55));
  assert.equal(await write, undefined);
  assert.equal(h.tiers, baseline);
  assert.equal(h.current.notice, undefined);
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

test('an idle disconnect holds cached snapshots and ignores section changes until reconnect', async () => {
  const h = harness();
  await start(h, settings(2, true));
  h.disconnect();
  h.change(settings(3, false));
  assert.equal(h.current.connection, 'disconnected');
  assert.equal(h.tiers.revision, 2);
  assert.equal(h.current.notice, undefined);
  await start(h, settings(1, false, 'second'));
  assert.equal(h.current.connection, 'connected');
  assert.equal(h.tiers.revision, 1);
  h.close();
});

test('a failed initial read leaves the client disconnected and can be retried', async () => {
  const h = harness();
  const refresh = h.refresh();
  await Promise.resolve();
  await Promise.resolve();
  h.requests[0].reject({ error_code: 'unauthorized_writer' });
  await refresh;
  assert.equal(h.current.connection, 'disconnected');
  await start(h, settings(1, false));
  assert.equal(h.current.connection, 'connected');
  h.close();
});

test('an empty resync blocks dispatch and retains cached values until a valid baseline arrives', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  h.resync();
  assert.equal(h.current.connection, 'degraded');
  assert.equal(h.tiers, initial);
  h.change(thresholds(2));
  assert.equal(await h.patch(initial, exitField, changeExit, exitDependencies), undefined);
  assert.equal(h.requests.length, 1);
  const next = thresholds(1, 50, 25, 'second');
  h.resync(next);
  assert.equal(h.current.connection, 'connected');
  assert.equal(h.tiers, next);
  assert.equal(await h.patch(initial, exitField, changeExit, exitDependencies), 'stale');
  assert.equal(h.requests.length, 1);
  h.close();
});

test('an empty list reply degrades the client and permits a bounded, deliberate retry', async () => {
  const h = harness();
  await start(h);
  assert.equal(h.current.connection, 'degraded');
  assert.deepEqual(h.current.snapshots, {});
  const initial = thresholds(1);
  assert.equal(await h.patch(initial, exitField, changeExit, exitDependencies), undefined);
  assert.equal(h.requests.length, 1);
  await start(h, initial);
  assert.equal(h.current.connection, 'connected');
  assert.equal(h.tiers, initial);
  assert.equal(h.requests.length, 2);
  h.close();
});

test('a degraded list reply marks cached values stale without treating the pipe as disconnected', async () => {
  const h = harness();
  const initial = thresholds(1);
  await start(h, initial);
  const refresh = h.refresh();
  h.requests.at(-1).reject({ error_code: 'degraded' });
  await refresh;
  assert.equal(h.current.connection, 'degraded');
  assert.equal(h.tiers, initial);
  assert.equal(await h.patch(initial, exitField, changeExit, exitDependencies), undefined);
  assert.equal(h.requests.length, 2);
  h.close();
});
