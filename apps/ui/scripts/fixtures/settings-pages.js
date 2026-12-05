import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { mount } from 'svelte';
import SettingsView from '../../src/views/SettingsView.svelte';
import '../../src/styles/index.css';

let epoch = 1;
const requests = [];
const action = (action_id) => ({ action_id, allowed: true, unavailable_reason: null });
const setting = (value, revision = 0) => ({
  value, source_revision: revision, source_profile_id: revision ? 'baseline' : 'defaults',
  policy_layer: 'tier_policy', conflict_or_skip_reason: null,
});
const sections = new Map([
  ['status', snapshot('status', {}, { scenario: 'unknown' })],
  ['general', snapshot('general', { locale: 'en', tray_icon_enabled: false }, {}, [
    action('general.set_locale'), action('general.set_tray_enabled'),
  ])],
  ['keepAwake', snapshot('keepAwake', { enabled: false }, {
    competing_keep_awake: [{ tool_id: 'powertoys_awake', active: true }, { tool_id: 'caffeine', active: false }],
  }, [action('keepAwake.set_enabled')])],
  ['tiers', snapshot('tiers', {
    enabled: false, drowsy_dwell_sec: 120, drowsy_enter_core_pct: 25, drowsy_exit_core_pct: 50,
    drowsy_enter_busy_cores: 0.5, drowsy_exit_busy_cores: 0.8, away_idle_override_sec: null,
  }, {}, [action('tiers.set_enabled')])],
]);

function snapshot(section, values, observed_context, actions = []) {
  return {
    section, revision: 1, connection_epoch: String(epoch),
    capability: {
      scope: 'session', write_role: 'authorized_writer', unavailable_reason: null, owner_hint: null,
      simulated: true,
    },
    observed_context, actions,
    desired_settings: {
      profile_id: 'baseline',
      values: Object.fromEntries(Object.entries(values).map(([key, value]) => [key, setting(value)])),
    },
    effective_tier_and_control: {}, verified_applied_settings: [],
  };
}

async function change(section, update) {
  const next = structuredClone(sections.get(section));
  next.revision++;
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

let loseNextReply = false;
mockIPC(async (command, { params } = {}) => {
  if (command === 'section_list') return { sections: [...sections.values()] };
  if (command === 'section_get') return sections.get(params.section);
  if (command === 'section_patch') {
    requests.push(params);
    const before = sections.get(params.section);
    if (params.connection_epoch !== before.connection_epoch || params.expected_revision !== before.revision) {
      throw { error_code: 'revision_conflict' };
    }
    const next = await change(params.section, (snapshot) => {
      for (const [field, operation] of Object.entries(params.patches)) {
        snapshot.desired_settings.values[field] = setting(operation.value, snapshot.revision);
      }
    });
    if (loseNextReply) {
      loseNextReply = false;
      await disconnect();
      throw { error_code: 'degraded', details: { write_outcome: 'uncertain' } };
    }
    return next;
  }
  throw new Error(`Unexpected IPC command ${command}`);
}, { shouldMockEvents: true });

window.settingsFixture = {
  requests,
  reorder: () => change('keepAwake', (snapshot) => snapshot.observed_context.competing_keep_awake.reverse()),
  setTier: (field, value) => change('tiers', (snapshot) => {
    snapshot.desired_settings.values[field] = setting(value, snapshot.revision);
  }),
  yieldGeneral: () => change('general', (snapshot) => {
    snapshot.capability.write_role = 'read_only_yielding';
    snapshot.capability.unavailable_reason = 'external_owner';
    snapshot.actions.forEach((action) => { action.allowed = false; });
  }),
  async reconnect() {
    await disconnect();
    await emit('sections-resynced', { sections: [...sections.values()] });
  },
  loseReply: () => { loseNextReply = true; },
};
mount(SettingsView, { target: document.body, props: { systemLanguage: 'en' } });
