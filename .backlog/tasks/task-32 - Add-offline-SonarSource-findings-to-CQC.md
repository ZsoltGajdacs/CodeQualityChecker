---
id: TASK-32
title: Add offline SonarSource findings to CQC
status: Done
assignee:
  - '@codex'
created_date: '2026-12-01T15:59:11Z'
updated_date: '2026-12-01T16:09:53Z'
labels: []
dependencies: []
type: feature
ordinal: 31000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Add local rule violations to execution-enabled CQC reviews using LGPL C# and TypeScript analyzers.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Only explicitly execution-enabled aggregate and fixed-scope reviews run the pinned offline analyzers.
- [x] #2 Native findings appear in summary, paged and raw reports with changed-line scope and no score deductions.
- [x] #3 Release includes replaceable analyzer dependencies and their legal materials, with offline verification.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Centralize Sonar eligibility and reuse existing language compilation contexts.
2. Add pinned LGPL C# and TypeScript integrations and project their findings through existing reports.
3. Update packaging and shared skills, then verify real fixtures, execution gating and offline release behavior.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Kept Sonar eligibility in the analysis policy and reused the language compilation contexts. Kept findings outside the scoring engine and delivered them through the existing report pages.

Pinned SonarJS 2.0.4 because the newer package tested had conflicting registry and bundled license terms. The older plugin runs with the compatible ESLint 8 API. The C# analyzer uses the pinned LGPL NuGet release.

Verified scope, gating, paging, missing-analyzer behavior, and the macOS package with network denied. The full .NET and TypeScript worker suites and CodeScene safeguard passed. SDK 10 SourceLink was disabled on the verification command because it rejects SHA-256 Git commits.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Execution-enabled CQC reviews now report local C# and TypeScript Sonar findings with native rules, severities, and locations. Existing scores are preserved. The distribution includes separately replaceable LGPL analyzers and their notices. Verified with synthetic projects and an offline packaged MCP smoke run.
<!-- SECTION:FINAL_SUMMARY:END -->
