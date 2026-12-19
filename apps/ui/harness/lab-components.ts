// What the lab can drive: each real component with the properties and states worth
// exploring. A control is a boolean, an enumeration or a number; the lab renders the
// component with the values the gallery posts. Sample texts come from ui-preview.ftl.
export type Control =
  | { name: string; type: 'boolean'; value: boolean }
  | { name: string; type: 'enum'; options: readonly string[]; value: string }
  | { name: string; type: 'number'; min: number; max: number; value: number };

export interface LabComponent {
  id: string;
  controls: readonly Control[];
  // The data-ui-component anchors this lab entry renders, for "Open in lab" (#324).
  anchors?: readonly string[];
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
  },
  {
    id: 'Button',
    controls: [
      { name: 'variant', type: 'enum', options: ['standard', 'accent', 'subtle'], value: 'standard' },
      { name: 'disabled', type: 'boolean', value: false },
    ],
  },
  {
    id: 'InfoBar',
    controls: [
      { name: 'tone', type: 'enum', options: ['info', 'success', 'caution', 'critical'], value: 'info' },
      { name: 'message', type: 'boolean', value: true },
      { name: 'action', type: 'boolean', value: false },
      { name: 'dismissible', type: 'boolean', value: true },
    ],
  },
  {
    id: 'Select',
    controls: [
      { name: 'value', type: 'enum', options: ['balanced', 'efficient'], value: 'balanced' },
      { name: 'disabled', type: 'boolean', value: false },
      { name: 'hideLabel', type: 'boolean', value: false },
    ],
  },
  {
    id: 'Slider',
    controls: [
      { name: 'value', type: 'number', min: 0, max: 100, value: 45 },
      { name: 'disabled', type: 'boolean', value: false },
    ],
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
  },
  { id: 'MetricBar', controls: [sample] },
  { id: 'CurvePreview', controls: [sample] },
  {
    id: 'Disclosure',
    anchors: ['disclosure-button', 'disclosure-panel'],
    controls: [
      { name: 'expanded', type: 'boolean', value: true },
      { name: 'disabled', type: 'boolean', value: false },
    ],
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
  },
];
