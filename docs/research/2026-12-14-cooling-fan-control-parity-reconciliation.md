# Archival reconciliation: GPT-6.2 and Claude reviews

> Provenance: GPT-6.2, 2026-12-15, after reading the independent Claude verification
> at f03aa1b and comparing it with the historical ChatGPT reviews. This note is
> non-normative. It neither edits the research body nor accepts amendments.

## Reading order and scope

The archived reviews preserve the evolution of the analysis, including provisional conclusions.
The current sources of authority remain ADR 0015 and its accepted amendments, not the reviews,
the prototype code or the research. Issue #121 records the implementation scope. Cooling remains P2.

The two prompts are the original French writing blocks supplied to the owner, not a verified
export of the messages actually submitted to Gemini. The context handoff is recovered from the
original conversation file (Git blob 856393ad8d337719c94ca1dc786923517e068ee9).
The three reviews are transcriptions of the original visible responses, with interactive visuals
converted into tables, descriptions or diagrams. Chat-specific citation markers and decorative
visuals are not portable. The earlier research reports themselves are not added by this commit.
No claim of byte-identical review transcription is made. The original scratch scripts for
GPT's extra experiments are not available here; the result tables and method are preserved.

## Reconciliation

- **B4:** GPT's initial criticism assumes rows are instants. Claude's verification establishes
  that the reported 20/50 counterexample is correct with rows as sensors, whereas the
  frame-major reading gives 50/50. The defect is ambiguous orientation, not necessarily a
  numerical error. Make both axes explicit in the future fixtures. Do not silently change
  either historical review.
- **ADR excerpt:** the Revision 2.1 prompt calls its §5 excerpt verbatim. Claude's verification
  identifies paraphrasing in the report's presentation of the ADR. For normative interpretation
  use the actual pinned ADR, not either reproduction of it.
- **Auto:** both reviews support deferring A5b. GPT's additional non-adaptive S4b comparison
  provides a useful control group but is not a hardware result or proof of superiority.
  The result table is historical evidence, not a reproducible benchmark until the exact
  modified script or an independently reproduced equivalent is available.
- **Avoid regions:** Claude confirms the step-limit contradiction; GPT adds the empty
  hardware-grid case. Separate a soft acoustic infeasibility from a hard physical/safety
  infeasibility and do not return an unrepresentable command.
- **ZOH:** distinguish historical coverage from active freshness; additionally guard
  insufficient elapsed time before subtracting the window in Rust.
- **Backend A:** verify the final applied command and recovery authority, not only the
  intermediate maximum of user and safety curves.
- **Fixture coverage:** both reviews agree that Appendix A checks fewer fixtures than
  advertised. Claude adds the Python/Rust rounding difference and detailed source corrections.
- **NativeAOT:** Claude establishes that some safeguards described as discoveries already
  exist in ADR 0015. The isolated-process architecture remains a candidate subject to #125.

See [Claude's verification](2026-12-14-cooling-fan-control-parity-verification.md) for its
independently checked findings and sources, and the [Revision 2.1 review](2026-12-14-cooling-fan-control-parity-review-rev2.1.md)
for GPT's additional experiments and objections. No hardware qualification or new numerical
verification was performed in this archival commit.
