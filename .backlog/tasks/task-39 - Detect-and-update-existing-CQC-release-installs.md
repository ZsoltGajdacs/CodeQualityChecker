---
id: TASK-39
title: Detect and update existing CQC release installs
status: Done
assignee:
  - '@codex'
created_date: '2026-12-03T13:50:36Z'
updated_date: '2026-12-03T14:21:14Z'
labels: []
dependencies: []
type: enhancement
ordinal: 38000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
The public installer prompts for a harness when there is no matching installed plugin and automatically refreshes existing installations on subsequent runs.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Both public release entrypoints refresh matching harnesses without input and report the targets and release.
- [x] #2 First and runtime-only installations retain interactive selection and cancellation.
- [x] #3 Discovery supports legacy release registrations and safely reports inventory failures.
- [x] #4 Installer tests cover successful and failed installation and update paths.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Pin first install and prompt-free reruns through the public entrypoints.
2. Separate release path resolution, harness selection, and release installation; match live registrations to the current release executable.
3. Refresh via the tagged installer, update install guides, and run public installer tests and quality checks.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Reproduced the previous cancellation on rerun with closed input. Moved release selection ahead of a shared install path and added discovery based on each client inventory and the plugin runtime command. Added disposable first-install and update fixtures, including older layouts and failed discovery. Real client verification passed using disposable settings. The existing tagged refresh enables refreshed plugins; the install guide explains this behavior.

All installer fixtures and the focused test against a freshly built archive passed. The CodeScene safeguard and ShellCheck passed. Full local acceptance initially reached the .NET reference suite and stopped because the pinned SDK was outside the default SDK search path; rerun with the repository-documented SDK override.

Full local acceptance passed with the pinned SDK, including installer tests against the newly built archive, package smoke checks, host parity, and live plugin verification in both clients.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
The public installer detects installed plugins tied to the current release location and refreshes the matching clients without prompting. First installation and runtime-only installations keep the client picker. Full local acceptance, disposable real client verification, ShellCheck, and the CodeScene safeguard passed.
<!-- SECTION:FINAL_SUMMARY:END -->
