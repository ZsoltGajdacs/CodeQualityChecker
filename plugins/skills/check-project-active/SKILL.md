---
name: check-project-active
description: Run CQC's active review of an entire project with authorized Maven or .NET execution. Returns quality and diagnostic summaries with a report ID for details, including applicable offline C# and TypeScript/React SonarSource findings.
---

# Check project quality actively

Resolve the current project's absolute root from the active workspace or working directory. In a Git checkout, use its repository root. This skill needs no arguments and always selects the project scope.

Use this check only when the user explicitly authorizes project-controlled restores, builds, and tests in the checkout. Read [the shared review guidance](../review-report.md) before starting. Call the plugin's CQC MCP tool `check_code_quality_active`. Client prefixes on MCP tool names can vary.

```json
{
  "request": {
    "projectRoot": "/absolute/path/to/project",
    "timeoutSeconds": 1200
  }
}
```

Honor any valid requested `configPath` or `timeoutSeconds`. The schema-v3 summary includes repository-wide family statuses, score distributions, and finding and diagnostic counts. It covers complexity and coverage, dependencies, duplication, hotspots, and test quality where supported. Missing evidence can leave assessments incomplete. Use the report ID with `get_report_page` to retrieve details, including any local C# and TypeScript/React SonarSource findings.

If the server is unavailable, report the connection failure. If the server is connected but the tool is missing, report that the configured server may be out of date.

Use the shared guidance to retrieve and interpret the report. Present the results without editing files unless the user requested improvements.
