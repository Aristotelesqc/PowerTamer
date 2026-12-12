// Build-time design selections. The development lab can import versions directly.
interface ComponentVersions {
  'settings-card': 'v1' | 'v2';
}

export const componentManifest: ComponentVersions = {
  'settings-card': 'v1',
};
