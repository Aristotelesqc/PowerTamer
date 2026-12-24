// The hosts RenderRail measures on, for this project (#457). Everything specific to PowerTamer
// about them is here; the scripts that read it (`scripts/geometry/run-contracts.mjs`,
// `host-gap.mjs`, `host-fonts.mjs`) know no product, page or font. Pure data.

export const HOSTS = {
  // The system whose results are evidence. Another system answers sooner and never judges.
  reference: 'windows',

  // The tag, in `contracts.mjs`, of a contract whose result depends on the reference's fonts
  // (LINUX-GAP.md). Elsewhere, without one of the fonts below, its result is advisory: shown,
  // and neither a pass nor a failure.
  advisoryTag: 'windows-fonts',

  // The tag of a contract that checks something only the reference has, such as its own fonts.
  // Elsewhere its result is always advisory: no stand-in can give it a meaning.
  referenceOnlyTag: 'windows-only',

  // Fonts measured to stand in for the reference's on another host (LINUX-GAP.md). They are downloaded for a run,
  // into its output folder, and never reach the application or this repository.
  fonts: {
    selawik: {
      // https://github.com/microsoft/Selawik, SIL Open Font License 1.1.
      url: 'https://github.com/microsoft/Selawik/releases/download/1.01/Selawik_Release.zip',
      sha256: '3f62c51e05e3b5a1e6241cf92a371f0be2ea1183aa87b30718bbd40832a8d423',
      family: 'Selawik',
      // The families `src/styles/tokens.css` asks for. The `system-ui` of `harness/tokens.css` is
      // not replaced: Chrome does not take it from fontconfig's rules (LINUX-GAP.md).
      replaces: ['Segoe UI Variable Text', 'Segoe UI Variable Display', 'Segoe UI'],
    },
  },

  // Pages the gap report sums up, each by the scenario ids that measure it.
  pages: {
    Status: '^settings-layout-status-',
    Tiers: '^settings-layout-tiers-',
    General: '^settings-layout-general-',
    'Component showcase': '^(showcase|settings-card-versions)-',
  },
};
