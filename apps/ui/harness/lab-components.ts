import { EXPLORATORY_ICONS, ICONS } from '../src/icons.ts';

// What the lab can drive: each real component with the properties and states worth
// exploring. A control is a boolean, an enumeration or a number; the lab renders the
// component with the values the gallery posts. Sample texts come from ui-preview.ftl.
export type Control =
  | { name: string; type: 'boolean'; value: boolean }
  | { name: string; type: 'enum'; options: readonly string[]; value: string }
  | { name: string; type: 'number'; min: number; max: number; value: number };

// A named state of the showcase matrix (#456): values for some of the entry's
// controls; the others keep their defaults.
export interface LabState {
  id: string;
  props: Readonly<Record<string, string | number | boolean>>;
}

export interface LabComponent {
  id: string;
  controls: readonly Control[];
  // The data-ui-component anchors this lab entry renders, for "Open in lab" (#324).
  anchors?: readonly string[];
  // The states the showcase matrix shows side by side, in light and dark. Empty when
  // the component cannot sit in a grid cell (a modal dialog opens in the top layer).
  states: readonly LabState[];
}

// The values the lab renders for a state: the entry's defaults, then the state's own.
export function stateValues(entry: LabComponent, state: LabState): Record<string, string | number | boolean> {
  return { ...Object.fromEntries(entry.controls.map(({ name, value }) => [name, value])), ...state.props };
}

// The lab entry that renders a component anchor, if any.
export function labFor(anchor: string | null | undefined): LabComponent | undefined {
  return anchor ? LAB_COMPONENTS.find(({ anchors }) => anchors?.includes(anchor)) : undefined;
}

const sample: Control = { name: 'value', type: 'number', min: 0, max: 100, value: 50 };

export const LAB_COMPONENTS: readonly LabComponent[] = [
  {
    id: 'ToggleSwitch',
    controls: [
      { name: 'checked', type: 'boolean', value: false },
      { name: 'disabled', type: 'boolean', value: false },
      { name: 'busy', type: 'boolean', value: false },
    ],
    states: [{ id: 'off', props: {} }, { id: 'on', props: { checked: true } }, { id: 'busy', props: { busy: true } }, { id: 'disabled-off', props: { disabled: true } }, { id: 'disabled-on', props: { checked: true, disabled: true } }],
  },
  {
    id: 'Button',
    controls: [
      { name: 'variant', type: 'enum', options: ['standard', 'accent', 'subtle'], value: 'standard' },
      { name: 'disabled', type: 'boolean', value: false },
    ],
    states: [{ id: 'standard', props: {} }, { id: 'accent', props: { variant: 'accent' } }, { id: 'subtle', props: { variant: 'subtle' } }, { id: 'disabled', props: { disabled: true } }, { id: 'accent-disabled', props: { variant: 'accent', disabled: true } }],
  },
  {
    id: 'InfoBar',
    controls: [
      { name: 'tone', type: 'enum', options: ['info', 'success', 'caution', 'critical'], value: 'info' },
      { name: 'message', type: 'boolean', value: true },
      { name: 'action', type: 'boolean', value: false },
      { name: 'dismissible', type: 'boolean', value: true },
    ],
    states: [{ id: 'info', props: {} }, { id: 'success', props: { tone: 'success' } }, { id: 'caution', props: { tone: 'caution', action: true } }, { id: 'critical', props: { tone: 'critical', action: true, dismissible: false } }, { id: 'title-only', props: { message: false } }],
  },
  {
    id: 'Select',
    controls: [
      { name: 'value', type: 'enum', options: ['balanced', 'efficient'], value: 'balanced' },
      { name: 'disabled', type: 'boolean', value: false },
      { name: 'hideLabel', type: 'boolean', value: false },
    ],
    states: [{ id: 'default', props: {} }, { id: 'efficient', props: { value: 'efficient' } }, { id: 'disabled', props: { disabled: true } }, { id: 'hidden-label', props: { hideLabel: true } }],
  },
  {
    id: 'Slider',
    controls: [
      { name: 'value', type: 'number', min: 0, max: 100, value: 45 },
      { name: 'disabled', type: 'boolean', value: false },
    ],
    states: [{ id: 'minimum', props: { value: 0 } }, { id: 'middle', props: { value: 45 } }, { id: 'maximum', props: { value: 100 } }, { id: 'disabled', props: { disabled: true } }],
  },
  {
    id: 'SettingsCard',
    anchors: ['settings-card'],
    controls: [
      { name: 'version', type: 'enum', options: ['compare', 'v1', 'v2'], value: 'compare' },
      { name: 'description', type: 'boolean', value: true },
      { name: 'icon', type: 'boolean', value: false },
      { name: 'stacked', type: 'boolean', value: false },
    ],
    states: [{ id: 'v1', props: { version: 'v1' } }, { id: 'v2', props: { version: 'v2' } }, { id: 'v1-icon', props: { version: 'v1', icon: true } }, { id: 'v2-icon', props: { version: 'v2', icon: true } }, { id: 'v1-stacked', props: { version: 'v1', stacked: true } }, { id: 'v2-stacked', props: { version: 'v2', stacked: true } }, { id: 'v1-title-only', props: { version: 'v1', description: false } }],
  },
  { id: 'MetricBar', anchors: ['metric-bar'], controls: [sample], states: [{ id: 'low', props: { value: 10 } }, { id: 'middle', props: { value: 50 } }, { id: 'high', props: { value: 95 } }] },
  { id: 'CurvePreview', anchors: ['curve-preview'], controls: [sample], states: [{ id: 'cool', props: { value: 30 } }, { id: 'warm', props: { value: 60 } }, { id: 'hot', props: { value: 85 } }] },
  {
    id: 'Disclosure',
    anchors: ['disclosure-button', 'disclosure-panel'],
    controls: [
      { name: 'expanded', type: 'boolean', value: true },
      { name: 'disabled', type: 'boolean', value: false },
    ],
    states: [{ id: 'collapsed', props: { expanded: false } }, { id: 'expanded', props: {} }, { id: 'disabled', props: { expanded: false, disabled: true } }],
  },
  {
    id: 'MonitorLayout',
    anchors: ['monitor-layout'],
    controls: [
      { name: 'arrangement', type: 'enum', options: ['side-by-side', 'portrait-left', 'three'], value: 'portrait-left' },
      { name: 'selected', type: 'enum', options: ['first', 'second', 'none'], value: 'first' },
      { name: 'unplaced', type: 'boolean', value: false },
      { name: 'commands', type: 'boolean', value: true },
    ],
    states: [{ id: 'side-by-side', props: { arrangement: 'side-by-side' } }, { id: 'portrait-left', props: {} }, { id: 'three', props: { arrangement: 'three' } }, { id: 'unplaced', props: { unplaced: true } }, { id: 'nothing-selected', props: { selected: 'none', commands: false } }],
  },
  {
    id: 'LoadMeter',
    controls: [{ name: 'value', type: 'number', min: 0, max: 100, value: 45 }],
    states: [{ id: 'low', props: { value: 10 } }, { id: 'middle', props: { value: 50 } }, { id: 'high', props: { value: 95 } }],
  },
  {
    id: 'RadioGroup',
    controls: [
      { name: 'value', type: 'enum', options: ['balanced', 'efficient'], value: 'balanced' },
      { name: 'description', type: 'boolean', value: true },
      { name: 'disabled', type: 'boolean', value: false },
      { name: 'busy', type: 'boolean', value: false },
    ],
    states: [{ id: 'balanced', props: {} }, { id: 'efficient', props: { value: 'efficient' } }, { id: 'title-only', props: { description: false } }, { id: 'busy', props: { busy: true } }, { id: 'disabled', props: { disabled: true } }],
  },
  {
    id: 'SettingsExpander',
    controls: [
      { name: 'expanded', type: 'boolean', value: false },
      { name: 'description', type: 'boolean', value: true },
      { name: 'summary', type: 'boolean', value: true },
      { name: 'icon', type: 'boolean', value: true },
      { name: 'disabled', type: 'boolean', value: false },
    ],
    states: [{ id: 'collapsed', props: {} }, { id: 'expanded', props: { expanded: true } }, { id: 'title-only', props: { description: false, summary: false, icon: false } }, { id: 'disabled', props: { disabled: true } }],
  },
  {
    id: 'NumberInput',
    controls: [
      { name: 'value', type: 'number', min: 10, max: 120, value: 30 },
      { name: 'disabled', type: 'boolean', value: false },
      { name: 'compact', type: 'boolean', value: false },
    ],
    states: [{ id: 'default', props: {} }, { id: 'maximum', props: { value: 120 } }, { id: 'compact', props: { compact: true } }, { id: 'disabled', props: { disabled: true } }],
  },
  {
    id: 'NavigationView',
    controls: [
      { name: 'current', type: 'enum', options: ['first', 'second', 'third'], value: 'first' },
      { name: 'groups', type: 'boolean', value: false },
    ],
    states: [{ id: 'first', props: {} }, { id: 'third', props: { current: 'third' } }, { id: 'groups', props: { groups: true } }],
  },
  {
    id: 'PopupMenu',
    controls: [
      { name: 'variant', type: 'enum', options: ['standard', 'accent', 'subtle'], value: 'standard' },
      { name: 'disabled', type: 'boolean', value: false },
    ],
    states: [{ id: 'standard', props: {} }, { id: 'accent', props: { variant: 'accent' } }, { id: 'subtle', props: { variant: 'subtle' } }, { id: 'disabled', props: { disabled: true } }],
  },
  {
    id: 'Dialog',
    controls: [
      { name: 'open', type: 'boolean', value: true },
      { name: 'size', type: 'enum', options: ['standard', 'wide'], value: 'standard' },
      { name: 'primary', type: 'enum', options: ['enabled', 'disabled', 'none'], value: 'enabled' },
    ],
    states: [],
  },
  {
    id: 'CalibrationDialog',
    anchors: ['calibration-dialog'],
    controls: [{ name: 'open', type: 'boolean', value: true }],
    states: [],
  },
  {
    id: 'Icon',
    anchors: ['icon'],
    controls: [
      { name: 'name', type: 'enum', options: ['all', ...ICONS, ...EXPLORATORY_ICONS], value: 'all' },
      { name: 'size', type: 'number', min: 12, max: 48, value: 20 },
    ],
    states: [{ id: 'size-12', props: { size: 12 } }, { id: 'size-16', props: { size: 16 } }, { id: 'size-20', props: {} }, { id: 'size-32', props: { size: 32 } }],
  },
];
