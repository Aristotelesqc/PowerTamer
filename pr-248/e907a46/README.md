# Shared module preferences in the exploratory preview

Composition e907a46320809d38116e4498634cb1f6e3327e51 advances the previous [Observation preview](../../pr-257/3ac5099) using
these public pull request heads.

- #248 Settings at a5a6e618788c2a8914039816ce9862429662b3b3.
- #254 shared machine scenarios at 61b27ed5ba6705aa5a52b6fb5417ef66f5d1f5e4.
- #255 hardware at 17f929849ff404b2901ac3c430df2f196c804cec.
- #256 dashboard at dc102f5207079f1679d220e3ea90ed4da3a0b376.
- #253 and #257 retain the inputs pinned by the previous preview.

The composed views use one confirmed preference source. ScenarioPanel owns the
display gate for scenario destinations, Settings publishes a confirmed change,
and the dashboard refreshes the affected tile without replacing its layout.
The merge retains the localized status and scenario-specific limitations.
No hardware adapter participates.

Chrome passed 517 invariants across 112 cases, including the settings layout,
both Select matrices, toggle switches and the new module path. Windows
WebView2 passed 50 Settings, 12 hardware and 21 dashboard invariants.
Hardware host driver d51547e00b0a3ab205240896a671177c75cd63fb adds
a readiness wait before pressing the curve slider key. This changes the
driver only. The installed system was outside this exercise.

## Reproduce the source tree

The local preview includes the binary-safe source patch and its SHA-256.
A detached replay worktree reconstructed Git tree 8c73f316dbdd97df23c34c488c401469dc5cc7c6
from feedc7ff4f743cd1a098177daebd60129638ebb4. Apply source/preview-source.patch with git apply
--index --binary on a fresh detached worktree at that base, and verify with
git write-tree. Use a local commit and locked dependencies for a rebuild.

## Executable SHA-256

- powertamer.exe DC79EC2D15496184299607113300E9C892C8FA75499E60C9831958C455D6B140
- powertamer-ui.exe 9FBEB116458F0CEFD5347CA85FAC1BD247BEF089F8F8A87481C3BE91D2D2803C
