---
id: TASK-18
title: Fix CQC Java initializer analysis and review reporting
status: Done
assignee:
  - '@codex'
created_date: '2026-11-24T11:59:00Z'
updated_date: '2026-12-01T07:07:58Z'
labels: []
dependencies: []
type: bug
ordinal: 18000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Source-only Java reviews could report structural diagnostics for valid initializers, omit selected production files from scoring, and suppress duplication.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 All Java initializer forms participate in static complexity and duplication without double counting.
- [x] #2 Partial duplication keeps verified findings and withholds affected scores.
- [x] #3 MCP reports expose incomplete assessments and diagnostic scope.
- [x] #4 Worker, .NET, package and validation project checks verify behavior.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Separate Java structural extraction from callable analysis.
2. Share structural input and evidence across complexity and duplication.
3. Project scoped diagnostics and score counts and update shared plugin guidance.
4. Verify worker, MCP, packaged validation and Code Health behavior.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
A packaged source-only review confirmed that initializer diagnostics cleared, static complexity assessments were available for the selected production files, and duplication completed. The structured report distinguishes repository-wide unsupported extensions from diagnostics scoped to selected files.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Separated Java executable discovery and measurement from callable and JaCoCo evidence. Added partial duplication and precise score and diagnostic scope, and updated the shared plugin guidance. Passed 31 Java worker tests, 200 .NET tests including compact constructor JaCoCo coverage, 20 packaging and installer tests, macOS package and both plugin smoke checks, and CodeScene checks across 44 eligible files.
<!-- SECTION:FINAL_SUMMARY:END -->
