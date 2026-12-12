---
id: TASK-42
title: Score C# initialization and source shared by projects
status: Done
assignee:
  - '@codex'
created_date: '2026-12-11T20:40:17Z'
updated_date: '2026-12-11T21:18:06Z'
labels: []
dependencies: []
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Static C# review withholds scores when authored initialization has no structural facts or when multiple projects are known to compile the same source. Handle both cases while preserving project-specific syntax and accurate clone findings.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Valid C# primary constructors and non-const field, property and event initializers have accurate static complexity and source locations. Edited regions can produce findings, and unrelated edits do not add findings for untouched initialization.
- [x] #2 Short or signature-only regions produce no duplication candidates. Long matching authored expressions can produce one real duplication group under existing thresholds. Ordinary methods, explicit wiring constructors and method coverage retain their behavior.
- [x] #3 Static review accepts a physical file with several definite compile memberships, preserves project classifications, partial types and differing preprocessor branches, and reports unresolved membership with file-scoped evidence.
- [x] #4 Shared code never matches itself, equivalent instances do not add file-level deductions, and independent authored bodies remain eligible for a real clone finding, including distinct declarations on the same line.
- [x] #5 A combined synthetic changed-scope fixture scores both requested families through both packaged MCP hosts. A negative fixture preserves genuine parse, configuration and unsupported-executable blockers.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [x] #1 Update documentation and canonical skills, run the repository verification gates, and record only public-safe evidence in Backlog.
<!-- DOD:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Capture the two failures in synthetic source-only fixtures. Cover an ordinary edit inside a type with initialization, a shared context file, and a combined fixture with all families able to score.
2. Extract authored initialization syntax into one Roslyn collector. Let SourceEvidence own evidence and diagnostics, and route valid regions through the same decision counting, token line counting and normalized fingerprints used for methods. Emit existing ExecutableFact records. Measure a primary constructor at baseline complexity one plus decisions in authored base arguments, and measure each non-const field, property or event initializer separately, including static initializers. Keep parameter declarations and defaults, synthesized record members and implicit work outside body measurements. Preserve current method identities, coverage and explicit constructor wiring rules.
3. Let SourceMembership return all definite project/file pairs and report unresolved membership at the affected file. Reuse source text and share parsed trees for equal Roslyn parse options. Retain separate project compilations, test classification and partial types. Keep distinct active preprocessor variants available for structural review. Scope this membership change to source-only analysis.
4. Give structural measurement an optional physical source identity based on repository-relative file, authored syntax anchor and construct kind. In the Rust and .NET reference scorers, coalesce equivalent candidates, compare differing variants only against other authored bodies, and attribute genuine matches to their project contexts without duplicating file-level findings or deductions. Put this logic at candidate and finding construction so it reuses existing graph, threshold and aggregation rules. Preserve compatibility for facts without physical source identity.
5. Update the ruleset, architecture guide and affected agent skills. Run focused C# and Rust tests, packaged MCP parity, locked Rust workspace tests, full local acceptance and CodeScene review and safeguard. Repeat an affected source-only scan with the updated package and inspect any remaining blockers separately.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Promoted the approved implementation plan. A separate task tracks top-level statements. Starting with synthetic regressions for initialization and linked source.

Reproduced both failures with synthetic tests. Added shared-source identity and finding attribution in both scoring hosts. Review caught a language-version boundary in Roslyn syntax parsing and a need to retain valid initializer evidence alongside malformed members. Added regressions for both. The first acceptance attempt stopped at a sandboxed build-cache lock.

Synthetic regressions and report paging verified valid initialization, source ranges, clone thresholds, physical identity, project variants and genuine blockers. Packaged source-only and active parity checks and CodeScene passed. A repeat source-only scan scored the affected production files and isolated the separate top-level statement blocker. No SonarMCP configuration is present.

The final patch passed full local acceptance, including Rust workspace checks, the reference suite, bundled workers, both host parity checks, and plugin validation. The CodeScene safeguard passed.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
C# review measures authored primary constructors and initializers. Source-only review analyzes shared files in each definite project and scores clone findings by authored source. Synthetic fixtures, packaged parity, full local acceptance and CodeScene verified the changes. Top-level statements are tracked in TASK-41.
<!-- SECTION:FINAL_SUMMARY:END -->
