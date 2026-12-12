---
id: TASK-41
title: Score C# top-level statements
status: Done
assignee:
  - '@codex'
created_date: '2026-12-11T20:54:23Z'
updated_date: '2026-12-12T06:29:30Z'
labels: []
dependencies: []
type: bug
ordinal: 40000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Static C# review treats authored top-level statements as an unsupported executable region. This can suppress static complexity for an entry point and duplication scores for other C# files in the comparison pool.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Valid top-level statements contribute static complexity with source locations and touched-line behavior.
- [x] #2 Duplication scores are available when the rest of the C# comparison pool is complete, and any independently eligible authored bodies follow the existing clone thresholds.
- [x] #3 Synthetic changed-scope fixtures cover top-level code, mixed declarations, and malformed syntax through both packaged MCP hosts.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Pin the current source-only failure with a synthetic Git fixture. Cover an entry-point-only file, an entry point followed by an authored type, and an unchanged entry point that currently prevents duplication scores for changed code. Exercise changed entry-point and type lines separately.
2. Add a dedicated C# top-level collector at the compilation-unit boundary. Emit a project-qualified, physical-file structural owner and one ExecutableFact for the authored entry-point statement span, with complexity one plus decisions across those statements. Reuse the executable traversal and extract fact construction shared with InitializationFacts. Collect top-level local functions separately and exclude their decisions from the enclosing entry-point measurement. Give linked entry points a stable file-based source identity and local functions their existing syntax anchors. Keep coverage and hotspot attribution on their existing authored facts.
3. Apply the existing changed-scope span rule. An edit within the entry-point span scores that body and an edit confined to a following type uses that type. Keep combined entry-point bodies out of the clone candidate pool by omitting duplication evidence, matching the existing module-body policy. Separately measured local functions use standard clone thresholds and the shared-source identity from TASK-42.
4. Replace the blanket unsupported diagnostic in source-only review with scoped evidence checks. Preserve real parse and configuration errors. Validate the effective C# language version, statement ordering and the one-entry-point-file rule when files are known to share a project. Report invalid regions without treating other valid authored code as unsupported. Keep active entry-point evidence handling on its current path.
5. Update the worker and MCP regressions for the old diagnostic and add packaged parity fixtures for valid and malformed programs. Verify exact complexity, touched-line selection, valid sibling evidence, entry-point clone exclusion and a genuine local-function clone. Update rules and canonical skills, run locked workspace tests, full local acceptance and CodeScene, then repeat an affected source-only scan and inspect the duplication result.

Refactoring before steps 2 and 4. Discover authored top-level statements once at the parsed-project boundary. Share that result between Roslyn output-kind selection, scoped diagnostics and fact collection so detection and measurement use the same compilation units and statements.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Approved the implementation plan and the shared discovery refactoring. Starting with synthetic regressions.

The synthetic changed-scope parity fixture reproduced missing entry-point scores. The baseline source-only scan reproduced the unsupported-statement blocker. Added fixture variants for a mixed file, a type-only edit, and a malformed entry point.

Added a shared parsed-project inventory and reused executable measurement for initialization and top-level regions. Review led to preserving valid local-function clone evidence alongside a malformed outer statement. Both local hosts agreed on the synthetic reports, and a source-only rerun completed the previously blocked duplication family. Full packaged acceptance is running.

Both packaged hosts passed valid, type-only and malformed changed-scope fixtures. Independent checks verified project cardinality, old language profiles and linked preprocessor variants. The final packaged source-only rerun completed all requested families on the same snapshot. The CodeScene safeguard passed. No SonarMCP configuration is present.

The final patch passed full local acceptance, including locked Rust workspace checks, the reference suite, bundled workers, packaged source-only and active parity, and installer and plugin validation. The final CodeScene safeguard passed.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Source-only C# review now scores authored top-level entry-point bodies and eligible local functions using a shared parsed-project inventory and structural measurement. Invalid top-level regions retain scoped diagnostics and valid local-function evidence. Both packaged hosts passed synthetic regressions and full local acceptance, and the affected source-only scan completed duplication scoring.
<!-- SECTION:FINAL_SUMMARY:END -->
