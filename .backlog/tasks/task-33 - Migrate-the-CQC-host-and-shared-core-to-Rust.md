---
id: TASK-33
title: Migrate the CQC host and shared core to Rust
status: Done
assignee:
  - '@codex'
created_date: '2026-12-01T20:03:52Z'
updated_date: '2026-12-01T21:30:33Z'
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
- [x] #2 The Rust and reference hosts pass side-by-side fixture, schema, reporting, and evidence checks.
- [x] #3 The Rust host passes the Apple Silicon release package, installer, and plugin checks.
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

Verified every public MCP tool against the .NET reference across the public fixture sets. Real C# and Maven execution produced compatible reference and coverage evidence, supported cached reuse in both directions, and rejected stale inputs. Also verified the Apple Silicon archive, checksum, isolated installer, and both plugin configurations. Rust workspace tests, strict Clippy, CodeScene, and a public fixture performance comparison passed.

Architecture checks are part of local Cargo verification. Removed the GitHub Actions architecture workflow and the architecture test step from the release workflow.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
The default Apple Silicon release launches the native Rust MCP host. Rust owns scoring, orchestration, execution coordination, evidence, and reports. The compiler workers remain separate and the .NET host remains an opt-in parity reference. Architecture checks run as part of local Cargo verification.
<!-- SECTION:FINAL_SUMMARY:END -->
