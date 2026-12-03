---
name: check-uncommitted-active
description: Run CQC's active review of staged, unstaged, and untracked changes with authorized Maven or .NET execution. Returns summary counts for touched code and a report ID for details, including applicable offline C# and TypeScript/React SonarSource findings.
---

# Check uncommitted code quality actively

Resolve the current Git repository's absolute root from the active workspace or working directory. This skill needs no arguments and always selects uncommitted changes.

Use this check only when the user explicitly authorizes project-controlled restores, builds, and tests in the checkout. Execution can cover more of the project than the report does. Read [the shared review guidance](../review-report.md) before starting. Call the plugin's CQC MCP tool `check_uncommitted_changes_quality_active`. Client prefixes on MCP tool names can vary.

```json
{
  "request": {
    "projectRoot": "/absolute/path/to/repository",
    "timeoutSeconds": 1200
  }
}
```

Honor any valid requested `configPath` or `timeoutSeconds`. The schema-v3 summary includes family statuses, score distributions, and finding and diagnostic counts for touched code. It covers complexity and coverage, dependencies, duplication, hotspots, and test quality where supported. Missing evidence can leave assessments incomplete. Use the report ID with `get_report_page` to retrieve details, including any local C# and TypeScript/React SonarSource findings on touched lines and in full new files.

If the server is unavailable, report the connection failure. If the server is connected but the tool is missing, report that the configured server may be out of date.

Use the shared guidance for scope handling and to retrieve and interpret the report. Present the results without editing files unless the user requested improvements.
