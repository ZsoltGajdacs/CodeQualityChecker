---
id: TASK-33
title: Migrate the CQC host and shared core to Rust
status: In Progress
assignee:
  - '@codex'
created_date: '2026-12-01T20:03:52Z'
updated_date: '2026-12-01T20:23:51Z'
labels: []
dependencies: []
type: feature
ordinal: 32000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Move MCP, orchestration, scoring, evidence, and reporting to Rust. Preserve language compiler workers at the edge and verify behavior parity before the Apple Silicon release cutover.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Automated architecture tests enforce the workspace dependency graph and domain purity.
- [ ] #2 The Rust and reference hosts pass side-by-side fixture, schema, reporting, and evidence checks.
- [ ] #3 The Rust host passes the Apple Silicon release package, installer, and plugin checks.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Add the reference harness and enforce crate dependencies and domain purity.
2. Move Roslyn behind a versioned worker boundary.
3. Port the shared pipeline and compare each slice with the reference host.
4. Cut over after parity, performance, and packaged installation checks.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Added Cargo dependency and domain purity tests, a black-box MCP parity harness, and a versioned Roslyn worker. The staged .NET host passed the source suite and package smoke checks. The native Rust inspection and paging slice passed source-only parity on all public fixture cases. The scoring and execution orchestration port, review tool parity, and Rust release cutover remain open.

Verified the architecture tests, Rust workspace tests, Clippy, and CodeScene safeguard. Inspection parity also covers explicit paths and staged, unstaged, and untracked Git scope. Inspection raw reports are compared as decoded JSON plus per-host byte-count and cursor checks. Hosted status-check enforcement and release cutover remain pending.
<!-- SECTION:NOTES:END -->
