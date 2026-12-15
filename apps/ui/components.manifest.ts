// Build-time design selections. The development lab can import versions directly.
interface ComponentVersions {
  'curve-preview': 'v1';
  'metric-bar': 'v1';
  'settings-card': 'v1' | 'v2';
}

export const componentManifest: ComponentVersions = {
  'curve-preview': 'v1',
  'metric-bar': 'v1',
  'settings-card': 'v1',
};

// Styles with no stable consumer must not enter the stable CSS bundle.
export const exploratoryStyles: ReadonlySet<string> = new Set([
  'metric-bar', 'curve-preview',
] satisfies (keyof ComponentVersions)[]);
