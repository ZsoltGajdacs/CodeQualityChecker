---
id: TASK-38
title: Split CQC into four explicit review tools and skills
status: Done
assignee:
  - '@codex'
created_date: '2026-12-03T10:25:58Z'
updated_date: '2026-12-03T10:38:52Z'
labels: []
dependencies: []
type: feature
ordinal: 37000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Expose explicit static and active review tools for whole projects and uncommitted changes. Agents should discover each check separately and know which assessments it returns and whether project commands can run.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Both MCP hosts expose four fixed-scope tools with strict inputs and descriptions covering execution, scope, and results.
- [x] #2 Static requests avoid project execution, and active requests produce supported evidence and findings at the selected review scope.
- [x] #3 Codex and Claude Code expose four shared skills with execution guidance and compatible installation from older release layouts.
- [x] #4 Public fixture tests cover mode selection, legacy input rejection, and report pagination.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Share fixed-review contract and route scope and mode at the MCP boundary in both hosts.
2. Add active skills and update reporting guidance and tagged installers.
3. Verify contracts, behavior, plugin discovery, and installation with public fixtures.
4. Run local acceptance and repository quality gates.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented the fixed-scope contract and routing in both MCP hosts, added shared active skills, and updated the test harnesses. The new catalog check failed against the previous package as expected. Source and contract checks pass. Packaged and installer validation is in progress.

Focused tool, package, and installer checks passed. Code Health findings in test and report helpers were resolved. The full packaged check caught a fixture initialized with an empty commit where a tracked baseline was required. The fixture now tracks its baseline before checking clean and changed scopes.

Release installers now keep tagged runtime and plugin assets paired in checkout and standalone modes. Added a public fixture test for installing a historical two-skill tag from a checkout with four current skills.

Full local acceptance passed, including both packaged hosts, offline packaged smoke, source and active report parity, real Maven and .NET evidence, release archive installation, and isolated Codex and Claude Code discovery. CodeScene review and safeguard passed. ShellCheck covered the release launcher. SonarMCP is inactive because the repository has no configuration.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Split fixed-scope CQC reviews into four explicit tools with matching Codex and Claude Code skills. Both hosts share the fixed request contract within their transport and preserve the existing analysis and paged report behavior. Release installers pair tagged plugin skills with their runtime and accept historical layouts. Full local acceptance and Code Health passed.
<!-- SECTION:FINAL_SUMMARY:END -->
