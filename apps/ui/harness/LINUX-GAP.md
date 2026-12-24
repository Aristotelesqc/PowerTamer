# What a Linux run is worth

Windows is the reference for this interface, and Linux has no Segoe UI. This report compares the same contracts of the
same commit on GitHub's `windows-latest` and `ubuntu-latest` runners, in Chrome 159.0.8154
([#457](https://github.com/Aristotelesqc/PowerTamer/issues/457)). It covers geometry in a browser on simulated data.
It says nothing about how a page looks, or about the native window.

Measured on 2026-12-24 at commit `53f314b` ([run and logs](https://github.com/Aristotelesqc/PowerTamer/actions/runs/51492460893)).
Two runs before it, at [`90072fb`](https://github.com/Aristotelesqc/PowerTamer/actions/runs/51487085014) and
[`282aa6e`](https://github.com/Aristotelesqc/PowerTamer/actions/runs/51489156693), gave the same figures. Every element
measured on Windows was also measured on Linux.

## Result

| Linux with | Contracts that agree with Windows | Checks that differ | Elements of the same size |
| --- | --- | --- | --- |
| [Selawik](https://github.com/microsoft/Selawik) | 26 of 26 | 0 | 6783 of 7030 (96 %) |
| its own fallback, DejaVu Sans | 23 of 26 | 6 | 3866 of 7030 (54 %) |

A contract agrees when it gives the same verdict on both systems and each of its checks has the same status. Two sizes are
the same when they differ by less than 0.5 px.

**Use Selawik.** The `RenderRail hosts` workflow does by default, and the [UI README](../README.md#contracts-on-linux) says
how to do it on your machine.

## With Selawik

| Page | Elements of the same size | Differences |
| --- | --- | --- |
| Status | 64 of 64 | none |
| Tiers | 154 of 160 | widths, up to 0.83 px |
| General | 218 of 224 | widths, up to 0.83 px |
| Component showcase | 94 of 94 | none |

- **Other pages and scenarios differ a little more.** Over every contract of the application, widths differ by up to 2.3 px.
- **A line can still wrap elsewhere.** It happens only on the Lighting page: in English with text at 200 %, one card is one
  line (32 px) taller on Linux, and at a width of 600 px another one is 16 px taller. Every check passes on both systems,
  since the layout absorbs the line.
- **RenderRail's own interface is not covered.** The workbench asks for `system-ui`, which Chrome on Linux still draws with
  DejaVu Sans. Its contracts agree, but in `harness-workbench` half of the elements have another width, by up to 10.2 px.
- **Icons are not the real ones.** Linux has no Segoe Fluent Icons, so it draws characters of another font in their place.

## With the fallback font

DejaVu Sans is wider, so more lines wrap: elements are up to 45 px wider or narrower, and whole pages get longer. Three
contracts give another verdict, all on the exploratory Cooling page in French, 480 px wide, with text at 200 %:

| Contract | What differs |
| --- | --- |
| `cooling-v2` | the window overflows by 21 px and the page's content by 36 px |
| `hardware-spaces` | the window overflows by 21 px and the page's content by 36 px |
| `exploration-scenarios` | the window overflows by 21 px, and the scenario list moves by 32 px when the scenario changes |

They carry the `windows-fonts` tag in [`contracts.mjs`](../scripts/geometry/contracts.mjs). Without Selawik, their result
on Linux is `ADVISORY`: neither a pass nor a failure.

## How far to trust it

| Kind of check | On Linux with Selawik |
| --- | --- |
| Alignment, containment, overlap, spacing, focus order, states, navigation | Same answer as Windows in every contract |
| Exact text width, or the point where a line wraps | A good estimate. Windows decides |
| Icons, sharpness and look of the text, colors, native window | Not measured. Use Windows |

A full run takes about eleven minutes on both systems, so Linux is not faster. It lets someone without Windows check a
change before Windows judges it.

This is a measurement of one day. A new page or a new contract can depend on fonts in a way these did not. To measure again:

```sh
gh workflow run renderrail-hosts.yml --ref <branch> -f compare=true
```

If a contract differs with Selawik too, `isAdvisory` in [`run-contracts.mjs`](../scripts/geometry/run-contracts.mjs), which
trusts any contract drawn with Selawik, no longer holds for it. Change that rule and update this page.
