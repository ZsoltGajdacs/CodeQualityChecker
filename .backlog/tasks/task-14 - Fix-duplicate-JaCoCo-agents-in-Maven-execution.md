---
id: TASK-14
title: Fix duplicate JaCoCo agents in Maven execution
status: Done
assignee:
  - '@codex'
created_date: '2026-11-23T19:50:00Z'
updated_date: '2026-12-01T07:07:58Z'
labels: []
dependencies: []
ordinal: 14000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
When Maven and CQC both attach JaCoCo agents, the test JVM can abort before producing coverage evidence.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Mixed Maven reactors reuse project instrumentation and fall back per module
- [x] #2 Reports use effective execution data and are attributed to the owning module
- [x] #3 The validation reactor reaches Surefire without the duplicate-agent crash
- [x] #4 Failed and cancelled builds withhold fresh evidence
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Configure JaCoCo per module in the Maven extension, publish explicit report metadata, verify the mixed reactor and the validation project.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
The mixed-reactor regression reproduced the duplicate bootstrap class and JVM abort before the fix. Verification covered inherited profile instrumentation, custom data files, mixed versions, skipped coverage, shared-path diagnostics, and early prepare-agent-integration. End-to-end verification confirmed the duplicate-agent crash was resolved and coverage evidence was collected. All 187 tests passed. The CodeScene safeguard passed for 13 eligible files.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
CQC reuses scheduled JaCoCo instrumentation per Maven module, adds fallback instrumentation where needed, and consumes module-owned reports from the effective execution data. The regression and end-to-end verification confirmed the duplicate-agent crash was resolved.
<!-- SECTION:FINAL_SUMMARY:END -->
