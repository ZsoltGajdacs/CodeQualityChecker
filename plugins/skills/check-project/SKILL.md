---
name: check-project
description: Run CQC's static review of an entire Java, C#, TypeScript, or React project. Returns static complexity, duplication, and Git-backed change hotspot assessments where available.
---

# Check project quality statically

Resolve the current project's absolute root from the active workspace or working directory. In a Git checkout, use its repository root. This skill needs no arguments and always selects the project scope.

Call the plugin's CQC MCP tool `check_code_quality` using this request, with the resolved root as `projectRoot`. Client prefixes on MCP tool names can vary.

```json
{
  "request": {
    "projectRoot": "/absolute/path/to/project"
  }
}
```

This check uses source, static configuration, and local Git history without running project restores, builds, or tests. It returns a schema-v3 summary with family statuses, scores, diagnostic counts, and a report ID for paging. Honor any valid requested `configPath` or `timeoutSeconds`.

If the server is unavailable, report the connection failure. If the server is connected but the tool is missing, report that the configured server may be out of date.

Use [the shared review guidance](../review-report.md) for report pagination and interpretation. Present the results without editing files unless the user requested improvements.
