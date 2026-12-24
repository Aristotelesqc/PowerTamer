# What a Linux run is worth

Windows is the reference for this interface, and Linux has no Segoe UI. This report compares the same contracts of the
same commit on GitHub's `windows-latest` and `ubuntu-latest` runners, in Chrome 159.0.8154
([#457](https://github.com/Aristotelesqc/PowerTamer/issues/457)). It covers geometry in a browser on simulated data.
It says nothing about how a page looks, or about the native window.

Measured on 2026-12-24 at commit `6bc0cf6` ([run and logs](https://github.com/Aristotelesqc/PowerTamer/actions/runs/51640924146)),
with the languages and the Monitors page of `dev`. [Earlier runs](https://github.com/Aristotelesqc/PowerTamer/pull/512) of the
26 contracts that existed before them gave the same verdicts, except `profiles-monitors` with the fallback font: it passed
before that merge.

## Result

| Linux with | Contracts that agree with Windows | Checks that differ | Elements of the same size |
| --- | --- | --- | --- |
| [Selawik](https://github.com/microsoft/Selawik) | 30 of 31 | 0 | 6823 of 7071 (96 %) |
| its own fallback, DejaVu Sans | 25 of 31 | 6 | 3875 of 7042 (55 %) |

A contract agrees when it gives the same verdict on both systems and each of its checks has the same status. Two sizes are
the same when they differ by less than 0.5 px. A contract can also differ in a check of its own, which the third column
does not count. Nor does it count the 17 checks that `profiles-monitors` did not reach with the fallback font, where it
stops early. The 29 elements it did not measure there are left out of the last column.

The one that differs with Selawik is `script-fonts`. It checks that Windows draws each script with its own font, so it can
only pass where those fonts are. It carries the `windows-only` tag, and its result on Linux is always `ADVISORY`: neither a
pass nor a failure.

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
- **A line can still wrap elsewhere.** On the Lighting page, in English with text at 200 %, one card is one line (32 px)
  taller on Linux, and at a width of 600 px another one is 16 px taller. In the drawing of the monitors, in French with text
  at 200 %, one screen is one line taller. Every check passes on both systems, since the layout absorbs the line.
- **RenderRail's own interface is not covered.** The workbench asks for `system-ui`, which Chrome on Linux still draws with
  DejaVu Sans. Its contracts agree, but in `harness-workbench` half of the elements have another width, by up to 10.2 px.
- **Icons are not the real ones.** Linux has no Segoe Fluent Icons, so it draws characters of another font in their place.

## With the fallback font

DejaVu Sans is wider, so more lines wrap: elements are up to 45 px wider or narrower, and whole pages get longer. Besides
`script-fonts`, five contracts give another verdict. The first three do so on the exploratory Cooling page in French, 480 px
wide, with text at 200 %:

| Contract | What differs |
| --- | --- |
| `cooling-v2` | the window overflows by 21 px and the page's content by 36 px |
| `hardware-spaces` | the window overflows by 21 px and the page's content by 36 px |
| `exploration-scenarios` | the window overflows by 21 px, and the scenario list moves by 32 px when the scenario changes |
| `component-languages` | from right to left, four lines of text are 2 to 3 px away from the reflection of their place |
| `profiles-monitors` | the name of a monitor is cut inside a word, and the contract stops there |

They carry the `windows-fonts` tag in [`contracts.mjs`](../scripts/geometry/contracts.mjs). Without Selawik, their result
on Linux is `ADVISORY` too. `profiles-monitors` is the exception: a contract that stops midway did not measure the rest, so
it stays a failure.

## How far to trust it

| Kind of check | On Linux with Selawik |
| --- | --- |
| Alignment, containment, overlap, spacing, focus order, states, navigation | Same answer as Windows in every contract |
| The fonts themselves, by language | None. Windows decides |
| Exact text width, or the point where a line wraps | A good estimate. Windows decides |
| Icons, sharpness and look of the text, colors, native window | Not measured. Use Windows |

A full run takes about eleven minutes on both systems, so Linux is not faster. It lets someone without Windows check a
change before Windows judges it.

This is a measurement of one day. A new page or a new contract can depend on fonts in a way these did not. To measure again:

```sh
gh workflow run renderrail-hosts.yml --ref <branch> -f compare=true
```

If a contract differs with Selawik too, look first for a defect in the contract. That is how `right-to-left-pages` was
found to read an arrow while it was still turning. If it checks something only Windows has, give it the `windows-only` tag,
and update this page.
