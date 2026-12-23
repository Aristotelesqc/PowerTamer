import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { mount } from 'svelte';
import { catalogOf, LANGUAGES, showLanguage } from '../../harness/languages.ts';
import SettingsView from '../../src/views/SettingsView.svelte';
import { SCENARIO_IDS, SCENARIO_INFO, scenarioOperations } from './scenarios.js';
import { realSettingsSnapshots, setting } from './settings-snapshots.js';
import '../../src/styles/index.css';

let epoch = 1;
let connected = true;
const experimental = new Map();
const requests = [];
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
const reads = [];

function validateTierPatch(values, patches) {
  for (const field of Object.keys(patches)) {
    const value = values[field].value;
    if (field === 'enabled' && typeof value === 'boolean') continue;
    if (field === 'away_idle_override_sec' && value === null) continue;
    const [min, max] = tierBounds[field] ?? [];
    const decimal = field.endsWith('_busy_cores');
    if (!(Number.isFinite(value) && (decimal || Number.isInteger(value)) && value >= min && value <= max)) {
      throw { error_code: 'out_of_bounds', details: { write_outcome: 'not_persisted', field } };
    }
  }
  for (const [enter, exit, gap] of tierGaps) {
    if (values[exit].value < values[enter].value + gap) {
      throw { error_code: 'invariant_violation', details: { write_outcome: 'not_persisted', field: exit } };
    }
  }
}

function yieldSection(section, reason) {
  return change(section, (snapshot) => {
    snapshot.capability.write_role = 'read_only_yielding';
    snapshot.capability.owner_hint = reason;
    snapshot.actions.forEach((action) => {
      action.allowed = false;
      action.unavailable_reason ??= reason;
    });
  });
}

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
  connected = false;
  experimental.clear();
  await emit('sections-resynced', null);
  epoch++;
  for (const [section, before] of sections) {
    sections.set(section, { ...before, connection_epoch: String(epoch) });
  }
}

const resync = () => {
  connected = true;
  return emit('sections-resynced', { sections: [...sections.values()] });
};

let nextWrite;
let rejectExplorationWrite = false;
// nextWrite('hold') keeps the next write pending, as a busy state, until releaseWrite().
let releaseWrite;
mockIPC(async (command, { params, connectionEpoch, key, value } = {}) => {
  if (command.startsWith('exploration_')) {
    const profile = new URLSearchParams(location.search).get('profile');
    const eligible = connected && profile === 'exploratory';
    if (command === 'exploration_admission') {
      return { eligible, profile, connection_epoch: eligible ? String(epoch) : null };
    }
    if (!eligible || connectionEpoch !== String(epoch)) throw new Error('Unverified fixture generation');
    if (command === 'exploration_get') return experimental.get(key) ?? null;
    if (command === 'exploration_set') {
      if (rejectExplorationWrite) {
        rejectExplorationWrite = false;
        throw new Error('Exploration write rejected by fixture');
      }
      experimental.set(key, value);
      return;
    }
  }
  if (command === 'section_list' || command === 'section_get') {
    reads.push({ command, params });
    return command === 'section_list' ? { sections: [...sections.values()] } : sections.get(params.section);
  }
  if (command === 'section_action') {
    if (params.section === 'general' && params.action_id.startsWith('updates.')) {
      requests.push(params);
      const descriptor = sections.get('general').actions.find((entry) => entry.action_id === params.action_id);
      if (!descriptor?.allowed) throw { error_code: 'action_unavailable' };
      if (params.action_id === 'updates.set_mode') {
        return change('general', (snapshot) => {
          snapshot.desired_settings.values.update_mode = setting(params.params.update_mode,
            params.params.update_mode === 'ask' ? 0 : snapshot.revision, 'hardware_baseline');
        });
      }
    }
    return sections.get(params.section);
  }
  if (command === 'section_patch') {
    requests.push(params);
    const before = sections.get(params.section);
    if (before.capability.write_role !== 'authorized_writer') {
      throw { error_code: 'action_unavailable', details: { unavailable_reason: before.capability.unavailable_reason } };
    }
    if (params.connection_epoch !== before.connection_epoch || params.expected_revision !== before.revision) {
      throw { error_code: 'revision_conflict', details: { write_outcome: 'not_persisted' } };
    }
    const outcome = nextWrite;
    nextWrite = undefined;
    if (outcome === 'hold') await new Promise((resolve) => { releaseWrite = resolve; });
    if (outcome === 'not_dispatched') {
      throw { error_code: 'degraded', details: { write_outcome: outcome, unavailable_reason: 'pipe_unavailable' } };
    }
    if (outcome === 'validation_rejected') {
      throw { error_code: 'invariant_violation', details: {
        write_outcome: 'not_persisted', field: 'drowsy_exit_core_pct',
      } };
    }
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
      if (outcome === 'persisted_apply_failed' && params.section === 'keepAwake') {
        Object.assign(snapshot.observed_context, {
          session_enabled: true, active: false, apply_error: 'power_set_request_failed',
        });
      }
      if (params.section === 'tiers') validateTierPatch(snapshot.desired_settings.values, params.patches);
    });
    if (outcome === 'uncertain') {
      throw { error_code: 'degraded', details: { write_outcome: 'uncertain' } };
    }
    if (outcome === 'persisted_apply_failed_superseded') {
      await change(params.section, (snapshot) => {
        const field = 'drowsy_exit_core_pct';
        snapshot.desired_settings.values[field] = setting(before.desired_settings.values[field].value, snapshot.revision);
      });
    }
    if (outcome === 'persisted_apply_failed' || outcome === 'persisted_apply_failed_superseded') {
      throw { error_code: 'degraded', details: {
        write_outcome: 'persisted_apply_failed',
        ...(params.section === 'keepAwake' && { reason: 'power_set_request_failed' }),
      } };
    }
    return next;
  }
  throw new Error(`Unexpected IPC command ${command}`);
}, { shouldMockEvents: true });

window.settingsFixture = {
  requests,
  reads,
  reorder: () => change('keepAwake', (snapshot) => snapshot.observed_context.competing_keep_awake.reverse()),
  setStatusState: (state) => change('status', (snapshot) => Object.assign(snapshot.effective_tier_and_control, state)),
  setKeepAwake: (fields) => change('keepAwake', (snapshot) => Object.assign(snapshot.observed_context, fields)),
  setTier: (field, value) => change('tiers', (snapshot) => {
    snapshot.desired_settings.values[field] = setting(value, snapshot.revision);
  }),
  yieldTiers: (reason = 'external_owner') => yieldSection('tiers', reason),
  setTiersUnavailable: (reason) => change('tiers', (snapshot) => {
    snapshot.capability.unavailable_reason = reason;
    snapshot.capability.write_role = reason ? 'read_only_yielding' : 'authorized_writer';
    for (const [field, initial] of Object.entries(defaults.tiers.desired_settings.values)) {
      snapshot.desired_settings.values[field] = reason ? { ...initial, value: null } : initial;
    }
    snapshot.actions[0] = { ...snapshot.actions[0], allowed: reason === null, unavailable_reason: reason };
  }),
  omitTierSettings: (fields) => change('tiers', (snapshot) => {
    for (const field of fields) delete snapshot.desired_settings.values[field];
  }),
  yieldGeneral: (reason) => change('general', (snapshot) => {
    snapshot.capability.write_role = 'read_only_yielding';
    snapshot.capability.unavailable_reason = reason;
    snapshot.actions[0] = { ...snapshot.actions[0], allowed: false, unavailable_reason: reason };
    snapshot.desired_settings.values.locale = setting(null, 0, 'hardware_baseline', reason);
  }),
  setLocale: (value) => change('general', (snapshot) => {
    snapshot.capability.write_role = 'authorized_writer';
    snapshot.capability.unavailable_reason = null;
    snapshot.actions[0] = defaults.general.actions[0];
    snapshot.desired_settings.values.locale = setting(value, snapshot.revision, 'hardware_baseline');
  }),
  // Replaces part of the updater state (docs/core-pipe-mock.md#updater-contract). The updater's reason
  // also gates the actions this page uses and the update mode, as the core does.
  setUpdates: (fields) => change('general', (snapshot) => {
    const updates = Object.assign(snapshot.observed_context.updates, structuredClone(fields));
    const reason = updates.unavailable_reason;
    for (const action of snapshot.actions) {
      if (['updates.check_now', 'updates.install_and_restart', 'updates.set_mode'].includes(action.action_id)) {
        let unavailable = reason;
        if (!unavailable && action.action_id === 'updates.install_and_restart') {
          if (!['available', 'staged'].includes(updates.phase)) unavailable = 'update_not_staged';
          else if (updates.blocked_by.length) unavailable = 'stream_lease_active';
        }
        if (!reason &&
            ['checking', 'downloading', 'verifying'].includes(updates.phase)) unavailable = 'update_in_progress';
        Object.assign(action, { allowed: unavailable === null, unavailable_reason: unavailable });
      } else if (action.action_id.startsWith('updates.') && reason === null) {
        Object.assign(action, { allowed: false, unavailable_reason: 'module_unimplemented' });
      }
    }
    const mode = snapshot.desired_settings.values.update_mode;
    snapshot.desired_settings.values.update_mode = { ...mode, conflict_or_skip_reason: reason };
  }),
  scenarios: SCENARIO_IDS,
  scenarioInfo: SCENARIO_INFO,
  // Puts the simulated core in a named scenario (scenarios.js); resolves once it is applied.
  async applyScenario(id) {
    if (!Object.hasOwn(SCENARIO_INFO, id)) throw new Error(`Unknown scenario ${id}. Known: ${SCENARIO_IDS.join(', ')}`);
    await scenarioOperations[id](window.settingsFixture);
  },
  disconnect,
  resync,
  async reconnect() {
    await disconnect();
    await resync();
  },
  emptyBaseline: () => emit('sections-resynced', { sections: [] }),
  rejectNextExplorationWrite: () => { rejectExplorationWrite = true; },
  nextWrite: (outcome) => { nextWrite = outcome; },
  releaseWrite: () => {
    const release = releaseWrite;
    releaseWrite = undefined;
    release?.();
    return !!release;
  },
};
// ?system=fr emulates a French Windows display language for the inherited choices.
// A pseudo-language of RenderRail (?system=ar-XB) shows the English messages through it.
const system = new URLSearchParams(location.search).get('system') ?? 'en';
const pseudo = LANGUAGES.find((language) => language.pseudo && language.tag === system);
if (pseudo) showLanguage(pseudo);
const systemLanguage = pseudo ? catalogOf(pseudo) : system;
// ?profile=exploratory mounts the exploratory shell exactly as a mock-capable host would.
const exploration = new URLSearchParams(location.search).get('profile') === 'exploratory'
  ? (await import('../../src/exploration/index.ts')).default : undefined;
// ?page=<id> opens that settings page first, and the URL follows navigation (without a
// reload), so RenderRail's copied command reopens the page that was inspected. Exploratory
// pages are left out of the URL: they only open inside an admitted session.
const initialPage = new URLSearchParams(location.search).get('page') ?? undefined;
const onPageChange = (page) => {
  const url = new URL(location.href);
  if (page && page !== 'status') url.searchParams.set('page', page);
  else url.searchParams.delete('page');
  if (url.href !== location.href) history.replaceState(history.state, '', url);
};
mount(SettingsView, {
  target: document.body,
  props: { systemLanguage, exploration, mockLaunch: !!exploration, initialPage, onPageChange },
});
// ?scenario=<id> starts the fixture in a named scenario (scenarios.js). data-scenario
// names the scenario asked for; data-scenario-applied is set only once it has been
// applied (to "" when none was asked for), so a contract waits on it rather than on
// `load`, which does not wait for this module's top-level await (#334). A scenario
// that fails to apply never sets it, and its rejection is an uncaught page error.
const requestedScenario = new URLSearchParams(location.search).get('scenario') ?? '';
if (requestedScenario) {
  document.documentElement.dataset.scenario = requestedScenario;
  await window.settingsFixture.applyScenario(requestedScenario);
}
document.documentElement.dataset.scenarioApplied = requestedScenario;
