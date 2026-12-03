---
id: TASK-37
title: Release CQC for Linux x86-64
status: Done
assignee:
  - '@codex'
created_date: '2026-12-03T08:43:12Z'
updated_date: '2026-12-03T09:59:19Z'
labels: []
dependencies: []
type: feature
ordinal: 36000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Extend automatic CQC distribution to Ubuntu 24.04 x86-64 and make the existing installer select the native release for Claude Code and Codex.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 One versioned release publishes the smoke-tested macOS arm64 and Linux x64 distributions with checksums.
- [x] #2 The README command installs or updates the native package and selected plugins on both supported platforms.
- [ ] #3 Shared packaging and installation flows are verified with native runtime checks and failure coverage.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Consolidate pinned runtime inputs and shared packaging while retaining the macOS entry point.
2. Add native Linux packaging and a matrix build with one draft and publish path.
3. Extend the standalone installer and user documentation.
4. Verify native packages, installers, failure recovery, and Code Health.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Consolidated release packaging and runtime locks, extended native package selection, and tested the draft and publish shell steps with disposable Git and release fixtures.
Apple Silicon local acceptance passed. Ubuntu x86-64 packaging and installation passed under emulation, including a locked rebuild, a minimal-runtime smoke test, and fresh install and update with both real plugins using local release fixtures. Code Health safeguard passed.
Hosted native Linux and dual-asset publication verification remain pending for an authorized release run.

Made the TypeScript session test launcher portable across Unix shells after reproducing the fixture failure on the baseline. The locked Rust workspace suite now passes on Apple Silicon and the Ubuntu x86-64 guest.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Added a shared macOS arm64 and Linux x86-64 packager, a two-platform release workflow, and native package selection in the one-line installer. Apple Silicon acceptance, emulated Ubuntu 24.04 release and installer verification, workflow failure fixtures, and Code Health passed. Closed at the user’s request with native hosted runner and actual publication verification deferred. The hosted release criteria remain unchecked.
<!-- SECTION:FINAL_SUMMARY:END -->
