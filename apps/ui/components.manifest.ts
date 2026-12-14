// Build-time design selections. The development lab can import versions directly.
interface ComponentVersions {
  'curve-editor': 'v1';
  'curve-preview': 'v1';
  'calibration-dialog': 'v1';
  'fan-control-card': 'v1';
  'sensor-card': 'v1';
  'metric-bar': 'v1';
  'settings-card': 'v1' | 'v2';
}

export const componentManifest: ComponentVersions = {
  'curve-editor': 'v1',
  'curve-preview': 'v1',
  'calibration-dialog': 'v1',
  'fan-control-card': 'v1',
  'sensor-card': 'v1',
  'metric-bar': 'v1',
  'settings-card': 'v1',
};

// Styles with no stable consumer must not enter the stable CSS bundle.
export const exploratoryStyles: ReadonlySet<string> = new Set([
  'fan-control-card', 'metric-bar', 'sensor-card', 'curve-preview', 'curve-editor', 'calibration-dialog',
] satisfies (keyof ComponentVersions)[]);
