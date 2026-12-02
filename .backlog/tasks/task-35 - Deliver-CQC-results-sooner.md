---
id: TASK-35
title: Deliver CQC results sooner
status: Done
assignee:
  - '@codex'
created_date: '2026-12-02T11:22:24Z'
updated_date: '2026-12-02T11:48:39Z'
labels: []
dependencies: []
type: enhancement
ordinal: 34000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Reduce time to a usable result in passive and active CQC reviews while preserving review scope, scores, and evidence.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Large uncommitted reviews batch Git hunks with equivalent results and preserve scope verification across supported languages.
- [x] #2 Repeat TypeScript reviews reuse a lazy worker with request-local state, deterministic results, and verified lifetime and failure handling.
- [x] #3 Packaged benchmarks show improvements and parity checks cover C#, Java, TypeScript, and mixed active and passive reviews.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [x] #1 Run workspace and full local acceptance checks, review canonical skills, and pass Code Health safeguards.
<!-- DOD:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Extract Git changed-file hunk collection, verify parity, and add an exact batch path with a single-file fallback.
2. Separate TypeScript transport from analysis and add TypeScript-scoped session ownership using shared subprocess lifecycle code.
3. Verify output and evidence parity, compare packaged timings, update architecture guidance, and run quality gates.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Extracted Git hunk collection and verified workspace parity before adding batching. Real Git fixtures cover nested mixed-language paths, staged deletion and recreation, renames, line-ending and attribute fallback, and repository index and hook isolation. Independent review identified a blocking filesystem-read edge, which was resolved by inspecting line endings through the existing cancellable Git subprocess runner.

Verified deterministic reports in synthetic baseline and candidate comparisons. A live source-edit probe confirmed that the final snapshot check rejects an edit made after discovery. The TypeScript session tests cover process fallback and recovery, request-local lint state, and isolation when React version detection would load a project package.

Full local acceptance passed for the Rust and reference packages, both clients, and C# and Maven execution evidence. Code Health safeguards passed. Baseline and candidate active reports with verified coverage matched on standalone C# and Java fixtures. The existing passive mixed fixture deliberately changes calculator behavior, so the active comparison uses output-equivalent source edits in its temporary copy.

Reviewed the canonical project and uncommitted skills against the packaged tool contracts. The architecture guide documents the internal lifecycle and Git comparison path.

Final packaged comparisons matched reports for the mixed active fixture in both scopes and verified coverage for both build-backed languages. Baseline comparisons confirmed faster large uncommitted reviews and repeat passive and active TypeScript reviews.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Batched eligible Git hunks in the shared review path and added a lazy reusable TypeScript worker. Preserved scope verification, deterministic reports, one-shot compatibility, and execution evidence. Packaged baseline comparisons, focused regressions, full local acceptance, and the Code Health safeguard passed.
<!-- SECTION:FINAL_SUMMARY:END -->
