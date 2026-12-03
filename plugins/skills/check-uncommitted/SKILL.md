---
name: check-uncommitted
description: Run CQC's static review of staged, unstaged, and untracked changes. Returns static complexity, duplication, and Git-backed change hotspot assessments for touched code where available.
---

# Check uncommitted code quality statically

Resolve the current Git repository's absolute root from the active workspace or working directory. This skill needs no arguments and always selects uncommitted changes.

Call the plugin's CQC MCP tool `check_uncommitted_changes_quality` using this request, with the resolved root as `projectRoot`. Client prefixes on MCP tool names can vary.

```json
{
  "request": {
    "projectRoot": "/absolute/path/to/repository"
  }
}
```

CQC uses source, static configuration, and local Git history without running project restores, builds, or tests. It assesses constructs touched in the working-tree diff against `HEAD` after applying normal exclusions. New files and rename destinations are reviewed in full.

The schema-v3 summary includes scored and unscored file counts where applicable, family statuses, diagnostic counts, and a report ID for paging. Honor any valid requested `configPath` or `timeoutSeconds`.

If the server is unavailable, report the connection failure. If the server is connected but the tool is missing, report that the configured server may be out of date.

Use [the shared review guidance](../review-report.md) for scope handling, report pagination, and interpretation. Present the results without editing files unless the user requested improvements.
