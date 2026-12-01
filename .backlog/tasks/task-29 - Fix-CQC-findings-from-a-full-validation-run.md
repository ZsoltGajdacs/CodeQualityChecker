---
id: TASK-29
title: Fix CQC findings from a full validation run
status: Done
assignee:
  - '@codex'
created_date: '2026-11-25T14:40:00Z'
updated_date: '2026-12-01T07:07:58Z'
labels: []
dependencies: []
type: bug
ordinal: 28000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resolve CQC findings in Java symbol and coverage resolution, TypeScript module resolution, and MCP report diagnostics.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Verified Maven contexts resolve generated Java members and report unresolved references precisely.
- [x] #2 JVM signatures and downstream JaCoCo probes produce correct module-owned coverage.
- [x] #3 TypeScript resolves supported assets and runtime subpaths while preserving genuine blockers.
- [x] #4 Report pagination filters diagnostics and separates scored, incomplete and not applicable entities.
- [x] #5 Packaged validation execution and cached evidence replay are verified against the baseline.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Correct Java resolver and dependency diagnostics with a Maven regression.
2. Index coverage signatures and handle erased types and enum constructors.
3. Merge validated downstream probes per production module.
4. Resolve TypeScript assets and runtime subpaths.
5. Improve report diagnostics and verify the package on the validation project.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
The Maven reactor fixture reproduced generated builder, getter-chain, and assertion failures. The resolver changes passed 32 Python worker tests and 7 Maven integration tests. JavaParser lexical calls to generated members on the current authored type remain a limitation.

The coverage regression reproduced incorrect type erasure. After the fix, 33 worker tests, Maven fixture tests, and 27 focused .NET integration and evidence tests passed.

Packaged-JAR and compiled-directory reactor scenarios covered complementary and downstream-only branch counts, skipped instrumentation, saved evidence, conflicting artifact bytes, unsupported agent versions, corrupt probes, and local XML fallback.

Nineteen TypeScript worker tests passed. Validation confirmed that supported asset and runtime imports resolve, and genuine configuration blockers remain visible.

The reporting changes passed 63 reporting and MCP tests, including filtering for a rare diagnostic, cursor binding, and score-count reconciliation. CodeScene gates passed for all five slices.

Final checks passed 39 Java worker tests, 19 TypeScript worker tests, 255 .NET tests, and package smoke tests with bundled runtimes. Package manifest and archive checksums passed. Packaged execution and saved-evidence replay produced matching family summaries.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Delivered Java bytecode resolution, JVM coverage aliases, module-owned downstream JaCoCo aggregation, TypeScript bundler resolution, and MCP report filtering and counts. Verified that packaged execution and cached replay produce matching summaries.
<!-- SECTION:FINAL_SUMMARY:END -->
