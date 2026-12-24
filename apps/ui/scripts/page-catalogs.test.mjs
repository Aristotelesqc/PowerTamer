import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { FluentBundle, FluentResource } from '@fluent/bundle';
import { languages } from './catalogs.mjs';
import { realSettingsSnapshots } from './fixtures/settings-snapshots.js';
import {
  codedKey, controlKeys, themeOf, themes, detectionSourceKeys, freshnessKeys, keepAwakeActiveKey, powerSourceKeys,
  readOnlyReason, reasonKey, sectionNoticeKey, sectionNoticeMessageKey, statusCauseKey, tierKeys,
} from '../src/views/section-presentation.ts';
import {
  updatesContext, updatesMessageKeys, updatesMessageSignatures, updatesStatus,
} from '../src/views/updates-presentation.ts';
import {
  lightingLoadKey, lightingLoadStates, lightingReasonKey, lightingReasons, plainText,
} from '../src/views/lighting-presentation.ts';

const files = ['ui', 'ui-mock', 'status', 'general', 'keep-awake-settings', 'tiers', 'monitors', 'lighting'];

const tiersSignatures = {
  'tiers-title': [],
  'tiers-enabled': [],
  'tiers-enabled-description': [],
  'tiers-runtime-unavailable': [],
  'tiers-setting-unavailable': [],
  'tiers-group-away': [],
  'tiers-away-idle': [],
  'tiers-away-description': [],
  'tiers-follow-windows': [],
  'tiers-group-drowsy': [],
  'tiers-drowsy-preset': [],
  'tiers-drowsy-preset-description': [],
  'tiers-preset-cautious': [],
  'tiers-preset-balanced': [],
  'tiers-preset-saver': [],
  'tiers-preset-custom': [],
  'tiers-custom-limits': [],
  'tiers-custom-summary': ['duration', 'preset'],
  'tiers-modified': [],
  'tiers-drowsy-dwell': [],
  'tiers-column-enter': [],
  'tiers-column-leave': [],
  'tiers-label-enter': [],
  'tiers-label-leave': [],
  'tiers-metric-busiest-core': [],
  'tiers-metric-all-cores': [],
  'tiers-metric-total': [],
  'tiers-metric-busy-cores': [],
  'tiers-metric-busy-cores-description': [],
  'tiers-busy-cores-help': ['floor'],
  'tiers-enter-core': [],
  'tiers-exit-core': [],
  'tiers-enter-total': [],
  'tiers-exit-total': [],
  'tiers-enter-busy-cores': [],
  'tiers-exit-busy-cores': [],
  'tiers-confirm-leave': [],
  'tiers-gap-rule': [],
  'tiers-reset-balanced': [],
  'tiers-draft-inherit': [],
  'tiers-save': [],
  'tiers-save-limits': [],
  'tiers-review-limits': [],
  'tiers-number-range-error': ['max', 'min', 'setting'],
  'tiers-pair-gap': ['gap', 'metric'],
  'tiers-pair-gap-points': ['gap', 'metric'],
  'tiers-percent-symbol': [],
  'tiers-override-duration': [],
  'tiers-range': ['max', 'min'],
  'tiers-invalid-number': [],
  'tiers-exit-gap': ['gap'],
  'tiers-exit-gap-points': ['gap'],
  'tiers-patch-gap': [],
  'tiers-overview': [],
  'tiers-effect-active': [],
  'tiers-effect-away': [],
  'tiers-effect-drowsy': [],
  'tiers-preset-cautious-description': ['duration'],
  'tiers-preset-balanced-description': ['duration'],
  'tiers-preset-saver-description': ['duration'],
  'tiers-preset-custom-description': [],
  'tiers-draft-unsaved': [],
  'tiers-manual-heading': [],
  'tiers-manual-title': [],
  'tiers-manual-unavailable': [],
};

// The arguments of a pattern in all its variants: plural forms differ between languages.
function argumentsOf(part) {
  if (part == null || typeof part !== 'object') return [];
  if (Array.isArray(part)) return part.flatMap(argumentsOf);
  if (part.type === 'var') return [part.name];
  assert.notEqual(part.type, 'func', `${part.name}() is outside the Fluent subset of ADR 0010`);
  return [part.selector, part.args, part.value, part.variants?.map(({ value }) => value)].flatMap(argumentsOf);
}

function signatures(locale) {
  const bundle = new FluentBundle(locale);
  const signatures = new Map();
  for (const file of files) {
    const source = readFileSync(new URL(`../../../locales/${locale}/${file}.ftl`, import.meta.url), 'utf8');
    const resource = new FluentResource(source);
    const ids = [...source.matchAll(/^([a-z][\w-]*)\s*=/gm)].map((match) => match[1]);
    assert.deepEqual(resource.body.map((message) => message.id), ids, `${locale}/${file} parse`);
    assert.deepEqual(bundle.addResource(resource), []);
    for (const id of ids) {
      const pattern = bundle.getMessage(id).value;
      assert.ok(pattern, id);
      const variables = [...new Set(argumentsOf(pattern))].sort();
      const errors = [];
      const args = Object.fromEntries(variables.map((name) => [name, 'example']));
      const formatted = bundle.formatPattern(pattern, args, errors);
      assert.deepEqual(errors, [], id);
      assert.doesNotMatch(formatted, /\\u00a0/i, `${locale}/${file}/${id} contains a literal no-break space escape`);
      signatures.set(id, variables);
    }
    if (file === 'tiers') {
      const tiers = Object.fromEntries(ids.map((id) => [id, signatures.get(id)]));
      assert.deepEqual(tiers, tiersSignatures, `${locale}/${file} message signatures`);
    }
  }
  return signatures;
}

test('page catalogs parse and have the message keys and arguments of English', () => {
  for (const locale of languages) assert.deepEqual(signatures(locale), signatures('en'), locale);
});

test('real Tiers distinguishes the saved preference and the unavailable runtime', () => {
  const { tiers } = realSettingsSnapshots();
  assert.equal(tiers.desired_settings.values.enabled.value, false);
  assert.equal(tiers.desired_settings.values.away_idle_override_sec.value, null);
  assert.equal(tiers.capability.unavailable_reason, null);
  assert.equal(tiers.effective_tier_and_control.effective_tier, 'unavailable');
  assert.equal(tiers.effective_tier_and_control.cause_code, 'tier_engine_unimplemented');
});

test('every authoritative tier cause has a localized Status explanation', () => {
  const model = readFileSync(new URL('../../../crates/powertamer/src/tiers/model.rs', import.meta.url), 'utf8');
  const causes = model.match(/^causes!\(([\s\S]*?)^\);/m)?.[1];
  assert.ok(causes, 'Find the authoritative Cause declaration');
  const codes = [...causes.matchAll(/^\s*\w+\s*=>\s*"([a-z_]+)",?\s*$/gm)].map((match) => match[1]);
  assert.equal(codes.length, causes.trim().split(/\r?\n/).length, 'Read every Cause variant');

  const catalogs = signatures('en');
  for (const code of [...codes, 'tier_engine_unimplemented', 'tiers_disabled', 'probable_local']) {
    const key = statusCauseKey(code);
    assert.notEqual(key, 'status-cause-unrecognized', code);
    assert.ok(catalogs.has(key), code);
  }
  assert.equal(statusCauseKey('future_code'), 'status-cause-unrecognized');
  assert.equal(statusCauseKey('constructor'), 'status-cause-unrecognized');
  assert.equal(statusCauseKey(undefined), 'status-cause-absent');
});

test('real Status and General snapshots select the expected messages', () => {
  const { status, general } = realSettingsSnapshots();
  const control = status.effective_tier_and_control;
  assert.equal(codedKey(control.effective_tier, tierKeys), 'status-tier-unavailable');
  assert.equal(codedKey(control.control_mode, controlKeys), 'status-mode-unavailable');
  assert.equal(codedKey(status.observed_context.power_source, powerSourceKeys), 'status-power-short-term');
  assert.equal(sectionNoticeKey(status), undefined);
  assert.equal(reasonKey(status.capability.unavailable_reason), 'ui-reason-read-only-section');
  assert.equal(general.observed_context.locale_scope, 'all_surfaces');
  assert.equal(readOnlyReason(general, general.desired_settings.values.locale, 'general.set_locale'), undefined);
  assert.equal(readOnlyReason(general, general.desired_settings.values.tray_icon_enabled, 'general.set_tray_enabled'),
    'ui-reason-tray-visibility-unimplemented');
  for (const [reason, noticeKey] of [
    ['config_unreadable', 'ui-section-degraded'],
    ['config_unavailable', 'ui-section-missing'],
    ['degraded', 'ui-section-degraded'],
    ['unavailable', 'ui-section-missing'],
  ]) {
    assert.equal(sectionNoticeKey({
      ...general, capability: { ...general.capability, write_role: 'read_only_yielding', unavailable_reason: reason },
    }), noticeKey);
  }
});

test('an unreadable Monitors preference file says what still works', () => {
  const { monitors, general } = realSettingsSnapshots();
  const unreadable = (snapshot) => ({
    ...snapshot, capability: { ...snapshot.capability, write_role: 'read_only_yielding', unavailable_reason: 'config_unreadable' },
  });
  assert.equal(sectionNoticeKey(unreadable(monitors)), 'monitors-view-unreadable');
  assert.equal(sectionNoticeMessageKey(unreadable(monitors)), 'monitors-view-unreadable-message');
  // Other sections keep the general notice and its reason.
  assert.equal(sectionNoticeKey(unreadable(general)), 'ui-section-degraded');
  assert.equal(sectionNoticeMessageKey(unreadable(general)), 'ui-reason-config-unreadable');
  assert.equal(sectionNoticeMessageKey(monitors), undefined);
});

test('real Keep-awake values and evidence retain unknown request state in every catalog', () => {
  const { keepAwake } = realSettingsSnapshots();
  const context = keepAwake.observed_context;
  const [tool] = context.competing_keep_awake;
  assert.equal(keepAwake.desired_settings.values.enabled.value, false);
  assert.equal(context.session_enabled, true);
  assert.equal(keepAwakeActiveKey(context.active), 'ui-unknown');
  assert.equal(keepAwakeActiveKey(tool.active), 'ui-unknown');
  assert.equal(keepAwakeActiveKey(true), 'keep-awake-tool-active');
  assert.equal(keepAwakeActiveKey(false), 'keep-awake-tool-inactive');
  assert.equal(codedKey(tool.detection_source, detectionSourceKeys), 'keep-awake-detection-process-and-config');
  assert.equal(codedKey(tool.process.freshness, freshnessKeys), 'keep-awake-freshness-observed');
  assert.equal(codedKey(tool.setting.freshness, freshnessKeys), 'keep-awake-freshness-stale');
  for (const locale of languages) {
    const keys = signatures(locale);
    for (const [key, variables] of [
      ['status-tier-unavailable', []], ['status-mode-unavailable', []], ['status-power-short-term', []],
      ['ui-reason-config-unreadable', []], ['ui-reason-config-unavailable', []], ['ui-reason-read-only-section', []],
      ['ui-reason-tray-visibility-unimplemented', []], ['general-language-all-surfaces', []],
      ['ui-patch-not-persisted', []], ['ui-patch-not-persisted-message', []],
      ['ui-patch-persisted-apply-failed', []], ['ui-patch-persisted-apply-failed-message', []],
      ['keep-awake-session-intent', ['state']], ['keep-awake-windows-request', ['state']],
      ['keep-awake-apply-pending', []], ['keep-awake-apply-error', []], ['keep-awake-reason-error', []],
      ['keep-awake-tool-source', ['source']], ['keep-awake-tool-process-freshness', ['freshness']],
      ['keep-awake-tool-config-freshness', ['freshness']],
    ]) assert.deepEqual(keys.get(key), variables, `${locale}/${key}`);
  }
});

test('theme setting is read-only when yielded, falls back to system and has every catalog', () => {
  const { general } = realSettingsSnapshots();
  assert.equal(readOnlyReason(general, general.desired_settings.values.theme, 'general.set_theme'), undefined);
  assert.equal(themeOf(undefined), 'system');
  assert.equal(themeOf('sepia'), 'system');
  assert.equal(themeOf('dark'), 'dark');
  for (const locale of languages) {
    const keys = signatures(locale);
    for (const key of ['general-theme', 'general-theme-description', 'general-theme-system-description',
      ...themes.map((theme) => `general-theme-${theme}`)]) assert.deepEqual(keys.get(key), [], `${locale}/${key}`);
  }
});

test('the updates status words every reported state and has every catalog', () => {
  const { general } = realSettingsSnapshots();
  const local = updatesContext(general);
  assert.equal(local.installed.label, 'v0.1.0-local');
  assert.deepEqual(updatesStatus(local), {
    title: { key: 'general-updates-unavailable-non_release_build' },
    detail: { key: 'general-updates-unavailable-non_release_build-detail' },
  });
  assert.deepEqual(updatesStatus({ ...local, unavailable_reason: 'install_location_unsupported' }).detail,
    { key: 'general-updates-unavailable-install_location_unsupported-detail' });
  const unknownReason = updatesStatus({ ...local, unavailable_reason: 'future_reason' });
  assert.deepEqual(unknownReason, { title: { key: 'general-updates-unavailable' } });

  const ready = { ...local, unavailable_reason: null };
  const target = { version: '0.2.0-dev.42', label: 'v0.2.0-dev.42', channel: 'dev' };
  assert.deepEqual(updatesStatus(ready), { title: { key: 'general-updates-phase-idle' }, detail: undefined });
  assert.deepEqual(updatesStatus({ ...ready, phase: 'up_to_date', last_checked_at_utc: '2026-12-18T09:30:00Z' }).detail,
    { key: 'general-updates-last-checked', args: { checked: '2026-12-18T09:30:00Z' } });
  assert.deepEqual(updatesStatus({ ...ready, phase: 'downloading', target, progress: { received_bytes: 1, total_bytes: 3 } }).detail,
    { key: 'general-updates-downloading-progress', args: { label: 'v0.2.0-dev.42', percent: 33 } });
  // A missing or unusable total still names the build.
  assert.deepEqual(updatesStatus({ ...ready, phase: 'downloading', target, progress: { received_bytes: 1, total_bytes: 0 } }).detail,
    { key: 'general-updates-build', args: { label: 'v0.2.0-dev.42' } });
  assert.equal(updatesStatus({ ...ready, phase: 'staged', target }).detail.key, 'general-updates-staged-detail');
  // Held by a safety check.
  assert.equal(updatesStatus({ ...ready, phase: 'staged', target, blocked_by: ['lease'] }).detail.key,
    'general-updates-staged-blocked');
  assert.equal(updatesStatus({ ...ready, phase: 'staged', target, blocked_by: ['passive_yielded', 'journal'] }).detail.key,
    'general-updates-staged-detail');
  // A refused install keeps the build staged and says why.
  const refused = (refusal_code, blocked_by = []) =>
    updatesStatus({ ...ready, phase: 'staged', target, refusal_code, blocked_by }).detail.key;
  assert.equal(refused('update_mock_running'), 'general-updates-update-mock-running');
  assert.equal(refused('update_other_session_active', ['other_session_active']), 'general-updates-update-other-session-active');
  assert.equal(refused('update_in_progress', ['lease']), 'general-updates-staged-blocked');
  assert.equal(refused('update_in_progress'), 'general-updates-staged-refused');
  // These checks do not hold back a confirmed install, so they cannot explain its refusal.
  assert.equal(refused('update_in_progress', ['passive_yielded', 'journal']), 'general-updates-staged-refused');
  assert.equal(refused('update_future'), 'general-updates-staged-refused');
  assert.equal(updatesContext({
    ...general, observed_context: { ...general.observed_context, updates: { ...general.observed_context.updates, refusal_code: 7 } },
  }).refusal_code, null);
  assert.equal(updatesStatus({ ...ready, phase: 'error', error_code: 'update_network_error' }).detail.key,
    'general-updates-update-network-error');
  assert.equal(updatesStatus({ ...ready, phase: 'error', error_code: 'update_disk_full' }).detail.key,
    'general-updates-update-disk-full');
  assert.equal(updatesStatus({ ...ready, phase: 'error', error_code: 'update_file_error' }).detail.key,
    'general-updates-update-file-error');
  assert.equal(updatesStatus({ ...ready, phase: 'error', error_code: 'update_future' }).detail.key, 'general-updates-error-other');
  assert.deepEqual(updatesStatus({ ...ready, phase: 'future_phase' }), { title: { key: 'general-updates-phase-unknown' } });
  assert.equal(updatesContext({ ...general, observed_context: { locale_scope: 'all_surfaces' } }), undefined);
  // A missing or malformed reason fails closed instead of reading as "the updater can act".
  const malformed = (unavailable_reason) => ({
    ...general, observed_context: { ...general.observed_context, updates: { ...general.observed_context.updates, unavailable_reason } },
  });
  assert.equal(updatesContext(malformed(undefined)).unavailable_reason, 'unknown');
  assert.equal(updatesContext(malformed(42)).unavailable_reason, 'unknown');
  assert.equal(updatesContext(malformed(null)).unavailable_reason, null);
  // A malformed timestamp would make Intl.DateTimeFormat throw; it degrades to no date instead.
  const checkedAt = (last_checked_at_utc) => updatesContext({
    ...general, observed_context: { ...general.observed_context, updates: { ...general.observed_context.updates, last_checked_at_utc } },
  }).last_checked_at_utc;
  assert.equal(checkedAt('not a date'), null);
  assert.equal(checkedAt('2026-12-18T09:30:00Z'), '2026-12-18T09:30:00Z');

  for (const locale of languages) {
    const keys = signatures(locale);
    for (const key of updatesMessageKeys) assert.deepEqual(keys.get(key), [], `${locale}/${key}`);
    for (const [key, variables] of Object.entries(updatesMessageSignatures)) {
      assert.deepEqual(keys.get(key), [...variables].sort(), `${locale}/${key}`);
    }
  }
});

test('every Lighting reason and load state the core reports has a sentence in every catalog', () => {
  const keys = [
    ...lightingReasons.map(lightingReasonKey), lightingReasonKey('future_code'),
    ...lightingLoadStates.map((state) => lightingLoadKey(state)), lightingLoadKey(undefined),
    lightingLoadKey('future_code'), lightingLoadKey('io_error'), lightingLoadKey('protocol_error'),
    lightingLoadKey('active_profile_differs', false),
    // Literal keys of LightingPage.svelte.
    'lighting-profile-missing', 'lighting-group-rules', 'lighting-group-openrgb', 'lighting-base-description-locked',
    'lighting-status-background', 'lighting-status-background-detail',
    'lighting-status-no-rule', 'lighting-status-no-rule-detail', 'lighting-capture-needs-server', 'lighting-status-restore-owed-detail',
    'lighting-status-restore-owed-background-detail', 'lighting-status-restore-owed-waiting-detail',
  ];
  assert.equal(lightingLoadKey('io_error'), 'lighting-state-uncertain');
  assert.equal(plainText('PowerTamer capture \u20681\u2069'), 'PowerTamer capture 1');
  assert.ok(keys.includes('lighting-reason-not_listed') && keys.includes('lighting-reason-not_confirmed'));
  for (const locale of languages) {
    const known = signatures(locale);
    for (const key of keys) assert.ok(known.has(key), `${locale}/${key}`);
  }
});

// A `%` that ends a line or a clause is a unit too ("Démarrage %"); elsewhere it can be the sign itself ("sans % pour").
const frenchBreak = / [;:!?»]|« |[\d}] (?:%|°C|tr\/min|Gio|min|ms|Hz|W|s|h)(?![\p{L}\d]|['’]\p{L})|[\p{L})] %(?=\s*$|[.,;)])/u;

test('French has no ordinary space before its punctuation and units', () => {
  const folder = new URL('../../../locales/fr/', import.meta.url);
  const catalogs = readdirSync(folder).filter((file) => file.endsWith('.ftl'));
  assert.ok(catalogs.length > 0);
  const breakable = catalogs.flatMap((file) => readFileSync(new URL(file, folder), 'utf8').split(/\r?\n/)
    .flatMap((line, index) => (!line.startsWith('#') && frenchBreak.test(line) ? [`${file}:${index + 1}`] : [])));
  assert.deepEqual(breakable, []);
});

test('the French spacing check knows a unit from a word', () => {
  for (const line of ['a = 5 %', 'a = { $n } s', 'a = { $n } h.', 'a = Démarrage %', 'a = Arrêt (min) %.', "a = '5 %'", 'a = Attention !']) {
    assert.match(line, frenchBreak);
  }
  for (const line of [
    'a = 5\u00a0%', 'a = { $n }\u00a0s', 'a = Démarrage\u00a0%', 'a = %', 'a = Un chemin sans % pour démarrer',
    "a = { $app } s'arrête", 'a = { $app } s’arrête',
  ]) assert.doesNotMatch(line, frenchBreak);
});
