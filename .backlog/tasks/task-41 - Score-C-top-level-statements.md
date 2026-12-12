---
id: TASK-41
title: Score C# top-level statements
status: To Do
assignee: []
created_date: '2026-12-11T20:54:23Z'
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
- [ ] #1 Valid top-level statements contribute static complexity with source locations and touched-line behavior.
- [ ] #2 Duplication scores are available when the rest of the C# comparison pool is complete, and any independently eligible authored bodies follow the existing clone thresholds.
- [ ] #3 Synthetic changed-scope fixtures cover top-level code, mixed declarations, and malformed syntax through both packaged MCP hosts.
<!-- AC:END -->
