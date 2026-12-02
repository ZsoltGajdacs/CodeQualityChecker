---
id: TASK-34
title: Exclude TypeScript module bodies from duplication scoring
status: Done
assignee:
  - '@codex'
created_date: '2026-12-02T10:57:51Z'
updated_date: '2026-12-02T11:08:20Z'
labels: []
dependencies: []
type: bug
ordinal: 33000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Top-level declaration lists with similar syntax can produce structural duplication findings across TypeScript modules that share no function bodies.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 TypeScript module bodies retain complexity evidence and are excluded from duplication.
- [x] #2 The synthetic module pair reports zero eligible candidates and the existing callable clone pair still groups through MCP.
- [x] #3 Ruleset and shared plugin guidance describe module-body eligibility.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Add worker and MCP regression coverage using synthetic TypeScript modules.
2. Add a duplication measurement option to the TypeScript worker and disable it for module bodies.
3. Align ruleset and plugin documentation.
4. Verify worker tests, Rust workspace, local packaged acceptance, and CodeScene.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Reproduced the finding through the TypeScript worker and the public MCP smoke fixture before applying the fix.

Applied module-body duplication exclusion in the worker and verified complexity evidence and function clone findings through both MCP hosts. Separated metric and finding assertions after CodeScene review. Independent review and behavioral verification passed.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
The worker retains complexity measurements for TypeScript module bodies and omits duplication evidence for those bodies. The synthetic module pair and the genuine function clone pair are covered by packaged MCP acceptance. Worker tests, the Rust workspace, full local acceptance, and the CodeScene safeguard passed.
<!-- SECTION:FINAL_SUMMARY:END -->
