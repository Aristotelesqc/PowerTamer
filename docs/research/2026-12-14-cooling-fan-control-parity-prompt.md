> Prompt context for [the cooling and Fan Control parity report](2026-12-14-cooling-fan-control-parity.md),
> Gemini 4 Neon (Deep Research), revision 2.1.

The prompt text given to the model was not captured with the share page, and the revision 2 review
(GPT-6.2) it answers is not stored here. What the report itself records about its inputs:

- a curated repository context handoff dated 2026-12-14, pinned to `dev` at `8059602`, PR #276 at
  `c534197` and PR #285 at `7bd8dad`;
- an ADR 0015 §5 excerpt supplied the same day (the verification found it to be a faithful
  paraphrase rather than a verbatim quote);
- the GPT-6.2 review of revision 2, whose eleven points section 1 answers one by one.

The mandate, as the report states its scope: compare Rem0o's Fan Control (up to V289) with
PowerTamer's accepted cooling decisions, propose how the pure engine (#121), Backend A (#122) and
the native adapters (#123 to #126) should reach functional parity without weakening ADR 0015's
safety rules, triage the exploratory UI prototypes #276 and #285, and support every numerical
claim with reproducible fixtures.

## Recovered conversation archive (2026-12-15)

The preceding paragraphs describe what the original coordinator had available. GPT-6.2
subsequently recovered the following material from the original PowerTamer conversation.
The exact Gemini-side submission remains unverified.

| Document | Scope |
| --- | --- |
| [Revision 2 prompt](2026-12-14-cooling-fan-control-parity-prompt-rev2.md) | Original proposed French prompt |
| [Repository context handoff](2026-12-14-cooling-fan-control-parity-context.md) | Original curated context file |
| [Revision 2.1 prompt](2026-12-14-cooling-fan-control-parity-prompt-rev2.1.md) | Original proposed French correction prompt |
| [Review of revision 1](2026-12-14-cooling-fan-control-parity-review-rev1.md) | GPT-6.2 historical review |
| [Review of revision 2](2026-12-14-cooling-fan-control-parity-review-rev2.md) | GPT-6.2 historical review |
| [Review of revision 2.1](2026-12-14-cooling-fan-control-parity-review-rev2.1.md) | GPT-6.2 historical review and non-adaptive comparison |
| [Reconciliation and archival limitations](2026-12-14-cooling-fan-control-parity-reconciliation.md) | Later clarifications, including B4 |

The research and Claude verification bodies remain unmodified. None of the archival material
changes the accepted ADRs.
