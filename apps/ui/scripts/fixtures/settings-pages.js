import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { mount } from 'svelte';
import SettingsView from '../../src/views/SettingsView.svelte';
import { realSettingsSnapshots, setting } from './settings-snapshots.js';
import '../../src/styles/index.css';

let epoch = 1;
const requests = [];
const defaults = realSettingsSnapshots();
if (new URLSearchParams(location.search).get('simulated') === 'true') {
  // Mirror the mock core's simulated provenance and distinct tier and session observations.
  for (const snapshot of Object.values(defaults)) {
    snapshot.capability.simulated = true;
    Object.assign(snapshot.effective_tier_and_control, {
      simulated: true, effective_tier: 'active', control_mode: 'disabled', cause_code: 'tiers_disabled',
    });
  }
  defaults.keepAwake.observed_context = { simulated: true, competing_keep_awake: null };
}
const sections = new Map(Object.entries(structuredClone(defaults)));

async function change(section, update) {
  const next = structuredClone(sections.get(section));
  next.revision++;
  next.desired_settings.revision = next.revision;
  update(next);
  sections.set(section, next);
  await emit('section-changed', { payload: { snapshot: next } });
  return next;
}

async function disconnect() {
  await emit('sections-resynced', null);
  epoch++;
  for (const [section, before] of sections) {
    sections.set(section, { ...before, connection_epoch: String(epoch) });
  }
}

const resync = () => emit('sections-resynced', { sections: [...sections.values()] });

let nextWrite;
mockIPC(async (command, { params } = {}) => {
  if (command === 'section_list') return { sections: [...sections.values()] };
  if (command === 'section_get') return sections.get(params.section);
  if (command === 'section_patch') {
    requests.push(params);
    const before = sections.get(params.section);
    if (params.connection_epoch !== before.connection_epoch || params.expected_revision !== before.revision) {
      throw { error_code: 'revision_conflict', details: { write_outcome: 'not_persisted' } };
    }
    const outcome = nextWrite;
    nextWrite = undefined;
    if (outcome === 'not_persisted' || outcome === 'uncertain_before_save') {
      throw { error_code: 'degraded', details: {
        write_outcome: outcome === 'not_persisted' ? outcome : 'uncertain', reason: 'config_io_failed',
      } };
    }
    if (outcome === 'old_epoch') {
      await disconnect();
      await resync();
      return { ...before, revision: before.revision + 1 };
    }
    const next = await change(params.section, (snapshot) => {
      for (const [field, operation] of Object.entries(params.patches)) {
        const initial = defaults[params.section].desired_settings.values[field];
        snapshot.desired_settings.values[field] = operation.op === 'inherit' ? initial :
          setting(operation.value, snapshot.revision, initial.policy_layer);
      }
      if (outcome === 'persisted_apply_failed') {
        Object.assign(snapshot.observed_context, {
          session_enabled: true, active: false, apply_error: 'power_set_request_failed',
        });
      }
    });
    if (outcome === 'uncertain') {
      throw { error_code: 'degraded', details: { write_outcome: 'uncertain' } };
    }
    if (outcome === 'persisted_apply_failed') {
      throw { error_code: 'degraded', details: {
        write_outcome: outcome, reason: 'power_set_request_failed', preference_saved: true, active: false,
      } };
    }
    return next;
  }
  throw new Error(`Unexpected IPC command ${command}`);
}, { shouldMockEvents: true });

window.settingsFixture = {
  requests,
  reorder: () => change('keepAwake', (snapshot) => snapshot.observed_context.competing_keep_awake.reverse()),
  setKeepAwake: (fields) => change('keepAwake', (snapshot) => Object.assign(snapshot.observed_context, fields)),
  setTier: (field, value) => change('tiers', (snapshot) => {
    snapshot.desired_settings.values[field] = setting(value, snapshot.revision);
  }),
  yieldGeneral: (reason) => change('general', (snapshot) => {
    snapshot.capability.write_role = 'read_only_yielding';
    snapshot.capability.unavailable_reason = reason;
    snapshot.actions[0] = { ...snapshot.actions[0], allowed: false, unavailable_reason: reason };
    snapshot.desired_settings.values.locale = setting(null, 0, 'hardware_baseline', reason);
  }),
  disconnect,
  resync,
  emptyBaseline: () => emit('sections-resynced', { sections: [] }),
  nextWrite: (outcome) => { nextWrite = outcome; },
};
mount(SettingsView, { target: document.body, props: { systemLanguage: 'en' } });
