// RenderRail component catalogue (#456, VISION §3 and §4): one entry for every component
// in src/components, for the workbench's showcase and for agents. The guide text lives in
// locales/*/ui-preview.ftl as preview-catalogue-<id>-purpose, -use and -a11y; versions
// come from components.manifest.ts. component-catalogue.test.mjs keeps this list, the
// component files, the lab entries and both catalogs in step.

export type Family = 'action' | 'input' | 'container' | 'feedback' | 'navigation' | 'data' | 'overlay' | 'icon';

export interface CatalogueEntry {
  // The component's file in src/components, without `.svelte`.
  file: string;
  // Kebab-case identity: the data-ui-component anchor where the component sets one,
  // the message prefix and the manifest key for versioned components.
  id: string;
  family: Family;
  // The lab entry (lab-components.ts) that renders it.
  lab: string;
  // Versions that exist side by side (src/components/<id>/<version>.svelte); the
  // manifest selects the shipped one.
  versions?: readonly string[];
  // Other catalogue entries it is built from.
  parts?: readonly string[];
  // Catalogue entries to weigh instead of or beside it.
  related?: readonly string[];
}

export const CATALOGUE: readonly CatalogueEntry[] = [
  { file: 'Button', id: 'button', family: 'action', lab: 'Button', related: ['popup-menu'] },
  { file: 'PopupMenu', id: 'popup-menu', family: 'action', lab: 'PopupMenu', parts: ['icon'], related: ['button'] },
  { file: 'ToggleSwitch', id: 'toggle-switch', family: 'input', lab: 'ToggleSwitch', related: ['settings-card', 'radio-group'] },
  { file: 'Select', id: 'select', family: 'input', lab: 'Select', related: ['radio-group'] },
  { file: 'Slider', id: 'slider', family: 'input', lab: 'Slider', related: ['number-input'] },
  { file: 'NumberInput', id: 'number-input', family: 'input', lab: 'NumberInput', parts: ['icon'], related: ['slider'] },
  { file: 'RadioGroup', id: 'radio-group', family: 'input', lab: 'RadioGroup', parts: ['radio-button'], related: ['select', 'toggle-switch'] },
  { file: 'RadioButton', id: 'radio-button', family: 'input', lab: 'RadioGroup', related: ['radio-group'] },
  { file: 'SettingsCard', id: 'settings-card', family: 'container', lab: 'SettingsCard', versions: ['v1', 'v2'], related: ['settings-expander', 'toggle-switch'] },
  { file: 'SettingsExpander', id: 'settings-expander', family: 'container', lab: 'SettingsExpander', parts: ['icon'], related: ['settings-card', 'disclosure-button'] },
  { file: 'DisclosureButton', id: 'disclosure-button', family: 'container', lab: 'Disclosure', parts: ['icon'], related: ['disclosure-panel', 'settings-expander'] },
  { file: 'DisclosurePanel', id: 'disclosure-panel', family: 'container', lab: 'Disclosure', related: ['disclosure-button'] },
  { file: 'InfoBar', id: 'info-bar', family: 'feedback', lab: 'InfoBar', parts: ['icon'], related: ['dialog'] },
  { file: 'NavigationView', id: 'navigation-view', family: 'navigation', lab: 'NavigationView', parts: ['icon'] },
  { file: 'LoadMeter', id: 'load-meter', family: 'data', lab: 'LoadMeter', related: ['metric-bar'] },
  { file: 'MetricBar', id: 'metric-bar', family: 'data', lab: 'MetricBar', versions: ['v1'], parts: ['load-meter'], related: ['curve-preview'] },
  { file: 'CurvePreview', id: 'curve-preview', family: 'data', lab: 'CurvePreview', versions: ['v1'], related: ['metric-bar'] },
  { file: 'MonitorLayout', id: 'monitor-layout', family: 'data', lab: 'MonitorLayout', related: ['radio-group'] },
  { file: 'Dialog', id: 'dialog', family: 'overlay', lab: 'Dialog', related: ['info-bar', 'calibration-dialog'] },
  { file: 'CalibrationDialog', id: 'calibration-dialog', family: 'overlay', lab: 'CalibrationDialog', versions: ['v1'], parts: ['dialog'] },
  { file: 'Icon', id: 'icon', family: 'icon', lab: 'Icon', related: ['button', 'settings-card'] },
];

export const FAMILIES: readonly Family[] = ['action', 'input', 'container', 'feedback', 'navigation', 'data', 'overlay', 'icon'];

// The catalogue entries a lab entry shows.
export const catalogueFor = (lab: string): readonly CatalogueEntry[] => CATALOGUE.filter((entry) => entry.lab === lab);
