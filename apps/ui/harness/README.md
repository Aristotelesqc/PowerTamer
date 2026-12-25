# RenderRail

RenderRail is PowerTamer's repository-native graphical development harness. It grows alongside the actual application, using its real components and rendering. This is development infrastructure, not a new end-user product.

- [VISION.md](VISION.md): long-term vision recorded at the owner's request, explicit owner directions and open architecture proposals; not a specification of shipped capabilities.
- [DESIGN.md](DESIGN.md): scoped initial design direction for RenderRail's own tooling UI, independent of the host's [DESIGN.md](../../../DESIGN.md).
- [Parent workstream #202](https://github.com/Aristotelesqc/PowerTamer/issues/202): live status, scoped sub-issues and acceptance.
- [UI README](../README.md#geometry-harness): existing commands, fixtures, contracts, report schemas, CDP inspection and native evidence workflow.

## Implemented baseline

Snapshot of the existing code and issue/PR records at [`feedc7ff`](https://github.com/Aristotelesqc/PowerTamer/tree/feedc7ff4f743cd1a098177daebd60129638ebb4). Status is a recorded baseline, not an independently rerun test report or a live issue mirror.

| Location | Existing capability |
| --- | --- |
| [`../scripts/geometry/core.mjs`](../scripts/geometry/core.mjs) | Pure serializable geometry/invariants and reports; no host or browser imports. |
| [`../scripts/geometry/adapter.mjs`](../scripts/geometry/adapter.mjs), [`overlay.mjs`](../scripts/geometry/overlay.mjs) | Playwright/CDP measurement and passive injected bounds/grid/spacing overlay. |
| [`../scripts/geometry/inspector.mjs`](../scripts/geometry/inspector.mjs) | Source/box/layout inspection when available. Attribution limitations must be explicit; do not infer verified causes. |
| [`../scripts/geometry/report-digest.mjs`](../scripts/geometry/report-digest.mjs), [`digest.mjs`](../scripts/geometry/digest.mjs) | Pure digest/comparison logic used by the gallery and runner, plus its Node CLI. |
| [`Gallery.svelte`](Gallery.svelte), [`Lab.svelte`](Lab.svelte), [`LabItem.svelte`](LabItem.svelte), [`lab-components.ts`](lab-components.ts), [`component-catalogue.ts`](component-catalogue.ts) | Development-only gallery, component lab and showcase (state matrix, catalogue guide), fixture frame controls, inspector and report panel. |
| [`../scripts/fixtures/scenarios.js`](../scripts/fixtures/scenarios.js) | Eleven named browser fixture scenarios at the recorded baseline, application mode and layout contracts. |
| [`../scripts/geometry/contracts.mjs`](../scripts/geometry/contracts.mjs), [`run-contracts.mjs`](../scripts/geometry/run-contracts.mjs) | Contract registry, unified browser geometry command and CI artifacts. |
| [`hosts.mjs`](hosts.mjs), [`../scripts/geometry/host-gap.mjs`](../scripts/geometry/host-gap.mjs), [`host-fonts.mjs`](../scripts/geometry/host-fonts.mjs) | Runs on a system other than the reference (#457): the project's reference, fonts and pages, the measured gap ([LINUX-GAP.md](LINUX-GAP.md)) and a stand-in font for Linux. Added after the baseline. |

Merged foundations: [#207](https://github.com/Aristotelesqc/PowerTamer/pull/207), [#209](https://github.com/Aristotelesqc/PowerTamer/pull/209), [#238](https://github.com/Aristotelesqc/PowerTamer/pull/238); [#232](https://github.com/Aristotelesqc/PowerTamer/pull/232) uses the harness on the exploratory shell. [#205](https://github.com/Aristotelesqc/PowerTamer/issues/205) is completed, with [closure evidence](https://github.com/Aristotelesqc/PowerTamer/issues/205#issuecomment-7640708932) including reported native geometry and negative fixture tests. This is not blanket visual or accessibility acceptance.

Open evidence and research: [#210](https://github.com/Aristotelesqc/PowerTamer/issues/210) (paired browser/native comparison demonstration), [#213](https://github.com/Aristotelesqc/PowerTamer/issues/213) (native owner visual acceptance of the Tiers editor), [#258](https://github.com/Aristotelesqc/PowerTamer/issues/258) (hybrid perceptual inspection study). At this baseline [#253](https://github.com/Aristotelesqc/PowerTamer/pull/253) (component versioning) and [#256](https://github.com/Aristotelesqc/PowerTamer/pull/256) (dashboard customization) are unmerged drafts, not implemented features of `dev`. Consult #202 and the PRs for live status. The existing harness and gallery are host-coupled above the pure geometry boundary; the long-term portability target does not imply the whole harness is currently independent.

## Start using the existing tools

**Browser preview, nothing to install:** <https://aristotelesqc.github.io/PowerTamer/harness/> ([#455](https://github.com/Aristotelesqc/PowerTamer/issues/455)). Rebuilt from `dev` on every merge; the toolbar shows "Browser preview". It renders in the browser on simulated data, so it is never native evidence: the application's own window is the reference ([#333](https://github.com/Aristotelesqc/PowerTamer/issues/333)). The site is served by GitHub Pages from the `renderrail-site` branch, which the `RenderRail browser preview` workflow writes; build it locally with `pnpm --dir apps/ui run build:renderrail` (output in `target/renderrail`, base `/PowerTamer/` unless `PT_RENDERRAIL_BASE` says otherwise). `pnpm --dir apps/ui run test:geometry -- --site ../../target/renderrail` serves the build under the same base, so set the same `PT_RENDERRAIL_BASE` you built with.

From the repository root, using the pinned Node and pnpm versions and installed dependencies:

```sh
pnpm --dir apps/ui run dev
# Open http://localhost:1420/harness/ in a browser.
# In a separate terminal, run:
pnpm --dir apps/ui run test:geometry -- --list
pnpm --dir apps/ui run test:geometry
```

The unified command starts its own Vite server on a separate port (14200 by default, with fallback if occupied), so the manual gallery server on 1420 can keep running. The gallery and Lab exercise real components and named fixtures; browser runs are geometry evidence, not native Windows visual acceptance. See the [UI README](../README.md#live-window-check) and [geometry harness instructions](../README.md#geometry-harness) for the existing verified isolated WebView2 attachment, capture, report digest, comparison and cleanup commands. Never attach tools to the live product instance.

## Gallery choice and research evidence

The completed scopes [#217](https://github.com/Aristotelesqc/PowerTamer/issues/217) and [#225](https://github.com/Aristotelesqc/PowerTamer/issues/225) record a written Histoire comparison and subsequent re-check, and the merged implementation retains the in-tree gallery. The original evaluation is referenced outside the repository; the report was not available to the author of this migration and has not been independently verified. Recover and publish the original report and prompt with provenance under `docs/research/` if available and appropriate for public release; otherwise document the gap and record the observed implementation choice without fabricating findings. Do not schedule a duplicate spike just because the historical vision mentioned one; reconsider adoption only when a concrete gap justifies it. Histoire is not an approved dependency.

## Boundaries

RenderRail development stays inside PowerTamer until an explicit owner decision to extract it; the current documentation does not authorize moving implementation elsewhere. A `RenderRail` repository exists on the owner's account with only a basic README; it holds no code, issues or documentation. The existing harness stays and evolves step by step toward the vision, dogfooded on PowerTamer work. The workbench is still evolving. Its independent Material 3 chrome (owner-chosen direction, not yet built), independent theme, in-context version swaps, WYSIWYG sandbox, named branching explorations and optional perception are future directions, not claims about this code. Shared repository rules, approved ADRs, localization, CSS architecture, security, isolated mock admission and review requirements remain in force. The tooling is not permitted to exercise real system authority. Reuse existing tools before adding dependencies, and keep development artifacts out of stable builds.
