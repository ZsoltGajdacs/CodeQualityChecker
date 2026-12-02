---
id: TASK-36
title: Recognize Reactor verification in Java test reviews
status: Done
assignee:
  - '@codex'
created_date: '2026-12-02T18:58:33Z'
updated_date: '2026-12-02T19:09:02Z'
labels: []
dependencies: []
type: bug
ordinal: 35000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recognize terminal Reactor StepVerifier calls as Java assertions and verify reactive method resolution with evaluated Maven classpaths.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Resolved terminal StepVerifier calls count as assertions and expectation-only or unrelated methods earn no credit.
- [x] #2 Dependency and test analysis share call resolution while preserving evidence and diagnostics.
- [x] #3 A public Maven fixture verifies complete and incomplete reactive classpaths.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [x] #1 Run full local acceptance and Code Health safeguards.
<!-- DOD:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Reproduce with a public Maven fixture, extract the Java assertion classifier, share call resolution within type analysis, verify classpath and assertion behavior, and update shared reporting guidance.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Reproduced missing assertion credit with fully resolved Reactor calls using a public fixture. Extracted assertion matching and shared call-site resolution without changing scorer gates. The packaged Maven fixture verified transitive test-scope resolution and incomplete-evidence handling when the transitive JAR is removed. An independent JavaParser limitation involving nested generic inference remains diagnosed as incomplete.

Independent review found no blocking issues. Baseline and updated workers returned identical facts for existing public Java fixtures and worker cases. Full local acceptance and CodeScene safeguard passed.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Recognizes resolved terminal StepVerifier calls as Java assertions, shares call-site symbol resolution, and documents how evaluated Maven classpaths affect reactive call resolution. A public packaged fixture verifies both assertion patterns, negative controls, test-scope isolation, and incomplete scoring with a missing transitive dependency. Existing Java facts were unchanged in parity checks. Full local acceptance and Code Health safeguards passed.
<!-- SECTION:FINAL_SUMMARY:END -->
