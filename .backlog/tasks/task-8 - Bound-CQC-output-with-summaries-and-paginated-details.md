---
id: TASK-8
title: Bound CQC output with summaries and paginated details
status: Done
assignee:
  - '@codex'
created_date: '2026-11-09T07:41:00Z'
updated_date: '2026-12-01T07:07:58Z'
labels: []
dependencies: []
ordinal: 8000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Large JSON-RPC analysis results can exceed the MCP client framing limit. Bound report delivery while preserving scoring.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 All inspection and analysis replies use bounded schema v2 summaries and details remain available through seven-tool MCP API.
- [x] #2 Immutable indexed temporary reports support filtering, lossless raw retrieval, expiration, eviction and bounded errors.
- [x] #3 Real stdio, lifecycle and regression tests pass; captured large report and original request are verified.
- [x] #4 Plugin guidance, docs, packaging and Code Health checks are updated and verified.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Separate summary contracts, projections, indexed report storage, cursors and bounded serialization. 2. Replace six responses and add get_report_page. 3. Verify pagination, lifecycle, size limits, raw reconstruction and unchanged scoring. 4. Update docs and plugin guidance, rebuild the package, and verify large-report replay.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Reproduced the framing failure and added a seven-tool stdio regression. Implemented schema-v2 summaries, indexed temporary storage, authenticated cursors, typed and raw pagination, and a shared byte limit. Review verified cleanup semaphore release, pending-byte accounting, file finding associations, and failed-cleanup handling. Wire and storage tests covered disposal and exact raw reconstruction. The package and both plugin smoke tests passed. All 6 packaging and 13 installer tests passed. The Code Health safeguard passed for 19 eligible files.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Replaced full MCP replies with schema-v2 summaries and a paginated retrieval tool. Added lossless raw access, bounded output, final byte limits, expiry, byte and count eviction, cancellation, and cleanup safeguards. Updated plugin 0.2.0 and the documentation. Passed 101 .NET tests, 6 packaging tests, 13 installer tests, bundled-runtime and both plugin smoke checks, and the Code Health safeguard. Large-report replay verified exact reconstruction and input preservation.
<!-- SECTION:FINAL_SUMMARY:END -->
