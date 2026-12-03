---
id: TASK-40
title: Resolve C# source-only compile membership
status: Done
assignee:
  - '@codex'
created_date: '2026-12-03T14:47:51Z'
updated_date: '2026-12-03T15:23:40Z'
labels: []
dependencies: []
type: bug
ordinal: 39000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Directory ownership misattributes linked C# sources, and blanket project diagnostics suppress static scores for supported compile settings.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Static C# review resolves supported linked and conditional compile items from the discovered repository snapshot.
- [x] #2 Unsupported or ambiguous compile settings report scoped incompleteness without suppressing independent files.
- [x] #3 Synthetic integration coverage verifies project ownership, scoring, and source-only operation.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Separate settings and scope resolution from Roslyn parsing.
2. Evaluate supported conditions and compile items in static Debug, with scoped diagnostics for unresolved membership.
3. Verify with synthetic fixtures, local acceptance and CodeScene.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Reproduced missing scores with a source-only MCP fixture. Separated file membership from Roslyn parsing and kept evidence-aware behavior on the existing path. Reviewed conditional test classification, output-only target recognition, and uncertain ownership. Focused integration checks passed; final Code Health and acceptance checks are in progress.

Verified conditional membership and ambiguity through synthetic regressions and both MCP hosts. Rust workspace tests, full local acceptance, and the CodeScene safeguard passed on the final patch.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Source-only C# analysis now resolves supported linked and conditional compile membership under the static Debug profile. It reports uncertainty at the affected file or project. The integration fixture verified restored scoring without executing project tools, and full local acceptance passed.
<!-- SECTION:FINAL_SUMMARY:END -->
