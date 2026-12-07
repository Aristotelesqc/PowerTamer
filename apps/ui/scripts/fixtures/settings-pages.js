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
const defaults = {
  status: {},
  general: { locale: 'en', tray_icon_enabled: false },
  keepAwake: { enabled: false },
  tiers: {
    enabled: false,
    away_idle_override_sec: null,
    drowsy_dwell_sec: 120,
    drowsy_enter_core_pct: 25,
    drowsy_exit_core_pct: 50,
    drowsy_enter_total_pct: 10,
    drowsy_exit_total_pct: 20,
    drowsy_enter_busy_cores: 0.5,
    drowsy_exit_busy_cores: 0.8,
    load_exit_confirm_samples: 2,
    manual_override_ttl_sec: 1800,
  },
};
const tierBounds = {
  away_idle_override_sec: [60, 7200],
  drowsy_dwell_sec: [30, 3600],
  drowsy_enter_core_pct: [5, 50],
  drowsy_exit_core_pct: [20, 95],
  drowsy_enter_total_pct: [2, 40],
  drowsy_exit_total_pct: [5, 80],
  drowsy_enter_busy_cores: [0.1, 2],
  drowsy_exit_busy_cores: [0.3, 4],
  load_exit_confirm_samples: [1, 5],
  manual_override_ttl_sec: [300, 14400],
};
const tierGaps = [
  ['drowsy_enter_core_pct', 'drowsy_exit_core_pct', 10],
  ['drowsy_enter_total_pct', 'drowsy_exit_total_pct', 5],
  ['drowsy_enter_busy_cores', 'drowsy_exit_busy_cores', 0.25],
];
const sections = new Map([
  ['status', snapshot('status', { scenario: 'unknown' })],
  ['general', snapshot('general', {}, [
    action('general.set_locale'), action('general.set_tray_enabled'),
  ])],
  ['keepAwake', snapshot('keepAwake', {
    competing_keep_awake: [{ tool_id: 'powertoys_awake', active: true }, { tool_id: 'caffeine', active: false }],
  }, [action('keepAwake.set_enabled')])],
  ['tiers', snapshot('tiers', {}, [action('tiers.set_enabled')])],
]);

function snapshot(section, observed_context, actions = []) {
  return {
    section, revision: 1, connection_epoch: String(epoch),
    capability: {
      scope: 'session', write_role: 'authorized_writer', unavailable_reason: null, owner_hint: null,
      simulated: true,
    },
    observed_context, actions,
    desired_settings: {
      profile_id: 'baseline',
      values: Object.fromEntries(Object.entries(defaults[section]).map(([key, value]) => [key, setting(value)])),
    },
    effective_tier_and_control: {}, verified_applied_settings: [],
  };
}

function validateTierPatch(values, patches) {
  for (const field of Object.keys(patches)) {
    const value = values[field].value;
    if (field === 'enabled' && typeof value === 'boolean') continue;
    if (field === 'away_idle_override_sec' && value === null) continue;
    const [min, max] = tierBounds[field] ?? [];
    const decimal = field.endsWith('_busy_cores');
    if (!(Number.isFinite(value) && (decimal || Number.isInteger(value)) && value >= min && value <= max)) {
      throw { error_code: 'out_of_bounds', details: { field } };
    }
  }
  for (const [enter, exit, gap] of tierGaps) {
    if (values[exit].value < values[enter].value + gap) {
      throw { error_code: 'invariant_violation', details: { field: exit } };
    }
  }
}

function yieldSection(section) {
  return change(section, (snapshot) => {
    snapshot.capability.write_role = 'read_only_yielding';
    snapshot.capability.unavailable_reason = 'external_owner';
    snapshot.actions.forEach((action) => {
      action.allowed = false;
      action.unavailable_reason = 'external_owner';
    });
  });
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
    if (before.capability.write_role !== 'authorized_writer') {
      throw { error_code: 'action_unavailable', details: { unavailable_reason: before.capability.unavailable_reason } };
    }
    if (params.connection_epoch !== before.connection_epoch || params.expected_revision !== before.revision) {
      throw { error_code: 'revision_conflict' };
    }
    const next = await change(params.section, (snapshot) => {
      for (const [field, operation] of Object.entries(params.patches)) {
        snapshot.desired_settings.values[field] = operation.op === 'inherit'
          ? setting(defaults[params.section][field])
          : setting(operation.value, snapshot.revision);
      }
      if (params.section === 'tiers') validateTierPatch(snapshot.desired_settings.values, params.patches);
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
  setLocale: (value) => change('general', (snapshot) => {
    snapshot.desired_settings.values.locale = setting(value, snapshot.revision);
  }),
  yieldGeneral: () => yieldSection('general'),
  yieldTiers: () => yieldSection('tiers'),
  async reconnect() {
    await disconnect();
    await emit('sections-resynced', { sections: [...sections.values()] });
  },
  loseReply: () => { loseNextReply = true; },
};
mount(SettingsView, { target: document.body, props: { systemLanguage: 'en' } });
