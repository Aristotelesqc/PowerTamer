import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createSectionClient } from '../src/section-client.ts';

function snapshot(section, revision, value) {
  return { section, revision, desired_settings: { values: { enabled: { value } } } };
}

const settings = (revision, value) => snapshot('tiers', revision, value);
const enable = { op: 'override', value: true };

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
  const baseline = settings(1, false);
  h.resync(baseline);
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
    section: 'tiers', expected_revision: 3, patches: { enabled: enable },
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
  assert.deepEqual(h.current.notice, { section: 'tiers', kind: 'rejected', code: 'invariant_violation' });
  assert.equal(h.requests.length, 2);
  h.close();
});

test('an interrupted patch blocks more writes until a read and never replays', async () => {
  const h = harness();
  const initial = settings(1, false);
  await start(h, initial);
  const patch = h.patch(initial, 'enabled', enable);
  h.requests.at(-1).reject({ error_code: 'timeout' });
  await patch;
  assert.equal(h.current.connection, 'disconnected');
  assert.equal(h.tiers, undefined);
  assert.equal(h.current.notice.kind, 'interrupted');
  await h.patch(initial, 'enabled', enable);
  assert.equal(h.requests.length, 2);
  await start(h, settings(2, true));
  assert.equal(h.tiers.desired_settings.values.enabled.value, true);
  assert.equal(h.requests.length, 3);
  h.close();
});

test('a disconnect during a patch invalidates any late response', async () => {
  const h = harness();
  const initial = settings(1, false);
  await start(h, initial);
  const patch = h.patch(initial, 'enabled', enable);
  h.disconnect();
  assert.equal(h.current.notice.kind, 'interrupted');
  h.requests.at(-1).resolve(settings(2, true));
  await patch;
  assert.equal(h.current.connection, 'disconnected');
  assert.deepEqual(h.current.snapshots, {});
  h.close();
});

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
