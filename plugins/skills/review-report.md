# CQC review reporting and follow-up

The static tools `check_code_quality` and `check_uncommitted_changes_quality` use source and static project configuration for static complexity and duplication, and local Git history for change hotspots. They skip saved coverage and reference evidence. Duplicate findings can reference unchanged counterparts.

The active tools `check_code_quality_active` and `check_uncommitted_changes_quality_active` run all five scoring families and applicable local SonarSource rules for C# and TypeScript/React. Execution runs in the checkout and can modify it through project build or test code. Normal build outputs remain available for reuse, and CQC writes evidence to `.cqc/`. The supported build and test integrations are Maven/JUnit 5 and SDK-style .NET/xUnit with VSTest. The bundled Sonar analyzers run offline. Their findings carry zero score deduction.

In an uncommitted review, deduction-based checks apply to touched members and dependency findings retain each applicable touched reference. New files and rename destinations are reviewed in full. Test helpers and fixtures contribute context for touched tests. Assertion credit comes from the test body and its reachable helpers. Report zero selected files as an empty uncommitted scope. If Git scope fails, report the failure. Keep the uncommitted scope in either case.

## Run active checks

An authorized active check can take 10–15 minutes, including when a follow-up check runs restores, builds, or tests. Set `request.timeoutSeconds` to `1200` (20 minutes) before starting an execution-enabled call, or use the valid timeout the user specified. If the MCP client has a separate configurable call deadline, set it at least 60 seconds longer than the CQC request timeout.

Wait for the original call to finish and retrieve its report when it returns. If the call times out, identify whether CQC or the MCP client reached its deadline when the error makes that clear. Confirm the original run has ended before retrying.

## Additional checks on request

Use `inspect_project` when module or language support is unclear and more detail is needed. For a follow-up with explicit paths, a Git comparison base, saved evidence, or a specific family, use `check_all` or the individual family tool. Pass `scope: "paths"` with repository-relative `paths`, or `scope: "changed"` with `gitBase` for a Git comparison. Choose `check_test_quality` for test structure, `check_duplication` for structural clones, or `check_dependencies` for semantic cycles, coupling, and configured boundaries. With `execute: false`, these tools can reuse matching local evidence and accept `reportPath` for a CQC coverage evidence file.

For a requested `.ts` or `.tsx` dependency check, use `check_dependencies` with `execute: false` for resolved module cycles and boundaries. The report's `class` kind represents a TypeScript source module. Explain dependency blockers such as missing packages or ambiguous project configuration. TypeScript supports static complexity, duplication, and dependency analysis. Test quality and coverage are unavailable for TypeScript.

Use `check_hotspots` for a focused source-only review. Its input supports `projectRoot`, `scope`, `paths`, `gitBase`, `configPath`, and `timeoutSeconds`. The `gitBase` option only changes file selection. Report the pinned HEAD window from `hotspotHistory` and explain low scores using the `editCommits`, `constructorParameters`, and `classLines` metrics. Uncommitted reviews select touched class declarations and score the whole class. File scores use the lowest included class score. A shallow or unavailable history can leave scores incomplete. TypeScript hotspot results represent authored classes.

Hotspot bounds come from `.cqc/config.json` or the explicitly supplied `configPath`. Omitted bounds use built-in defaults. By default the constructor penalty starts at eight parameters. Source-only checks read configuration without creating it. Explicit execution seeds the project config when publishing evidence and preserves an existing file.

For TypeScript bundler projects, existing CSS, PNG, SVG and `?url` assets can resolve without contributing source dependency edges. A missing recognized asset remains unresolved even if a wildcard declaration supplies its type. Treat `typescript.configuration_deprecation` for `baseUrl` as an advisory and check for separate blocking configuration diagnostics.

Duplication checks require at least four lines of body code. Signatures, comments, blank lines, brace-only lines, and separately analyzed nested bodies are excluded from the count. A project can raise the minimum with `duplicateMinLines`. Node-count and similarity thresholds also apply.

TypeScript module-level statements contribute to static complexity. Duplication checks exclude the combined module body and assess separately measured bodies under the usual thresholds.

When diagnostics identify a legacy reference manifest or changed or missing build outputs, explain which assessments lack evidence. The current manifests verify Maven classpath entries and .NET assemblies in their existing locations. Refresh them through an authorized active run when the requested assessment needs that evidence.

Maven execution collects coverage from a module's own tests and from downstream tests in the same reactor when their JaCoCo execution data matches the module's compiled classes. A valid local report remains available if downstream data cannot be used. Explain missing coverage using the module and class attribution in the diagnostics.

## Retrieve the completed report

Inspection and check responses contain schema-v3 summaries in `structuredContent`, including the report ID, expiry, fingerprints, counts, family statuses, score distributions, and diagnostic code counts. Use `get_report_page` to retrieve the relevant details before making location-specific claims or applying changes.

Call `get_report_page` with a nested request such as `{"reportId":"<id>","section":"findings","family":"code","limit":50}`. Available sections are `files`, `modules`, `entities`, `findings`, `diagnostics`, `metrics`, and inspection `prerequisites`. Use `family` and `entityId` only where applicable. Follow `nextCursor` until null for sections needed by the requested review, preserving the same filters. Pages default to 50 records and accept 1–200; the 512 KiB response budget can return fewer records. Entity lists show score/status and detail counts; fetch metrics separately when needed.

When the summary contains `sonar`, retrieve that family's findings and any diagnostics. Include the analyzer's rule ID, severity, and location in the review. An incomplete Sonar family can still include findings from the rules that ran.

A non-null cursor means more records exist. Source-only production entities expose `staticComplexity`. The code family exposes `staticComplexityScores`, `scoredFileCount`, and `unscoredFileCount` with `scores` omitted. Score distributions include class and file entities. Use the file counts when explaining how much selected production code was scored. Incomplete assessments expose blockers when available. Duplication can report verified matches while an incomplete language comparison pool prevents numeric scores.

Use `entityStatusCounts` to report scored, incomplete, and not-applicable totals across class and file entities. Source-only code summaries count their static scores.

Diagnostic groups include scoped counts when available. `selectedCount` counts diagnostic records in selected files, `contextCount` counts records in other repository files, and `projectWideCount` counts repository-wide records. Omitted scope counts represent zero for that scope in scoped reports. Diagnostic pages list selected-file entries first. Use the detailed parser or configuration message, construct, and line range when available to explain incomplete static assessments. For `unsupported_language`, report the distinct repository-wide `extensions` in the summary. Use the `files` section to verify whether a particular path was selected.

Source-only C# reviews use a static Debug profile and resolve supported linked sources, compile globs, and conditional compile items. A linked file can contribute to multiple definite project contexts, and clone findings count its authored body once. A file can be selected by Git while its compile membership remains unresolved. Use `csharp.compile_configuration` details to explain unresolved conditions or unsupported settings. Static complexity and duplication measure authored primary-constructor base arguments and non-const field, property, and event initializers. Source-only reviews score the combined top-level entry point for static complexity and compare any eligible local function bodies for duplication. Check `csharp.parse` details when language version or syntax blocks an entry point. Evidence-aware reviews can still report `csharp.unmodeled_executable` for top-level statements.

Use `diagnosticCode` to retrieve a specific diagnostic or prerequisite by exact code. For example, request `{"reportId":"<id>","section":"diagnostics","diagnosticCode":"java.classpath_conflict"}` and keep the filter when following `nextCursor`.

For Java dependency analysis, use the location and construct on unresolved symbol diagnostics to identify the affected reference. Check classpath and context diagnostics before interpreting an unresolved-call total. One missing dependency can leave several calls in a fluent chain unresolved. For Maven, an authorized active review refreshes the evaluated main and test classpaths, including transitives.

Resolved Reactor StepVerifier terminal verification calls count as Java assertions. Expectations without terminal verification and `verifyLater()` by itself earn zero credit. A test with incomplete call evidence stays incomplete. Use the affected test's evidence and call locations when explaining an assertion finding.

For `java.coverage_signature_ambiguous`, report the owning Maven module and the JVM signature listed in `construct`. CQC withholds the affected method's coverage when several authored methods match that entry.

For an oversized individual record or when the complete original report is needed, request unfiltered `section: "raw"` pages. Concatenate `rawChunk` strings in cursor order and parse the resulting JSON. Retrieval uses an immutable snapshot without rerunning analysis or executing project code.

Reports expire after 60 minutes, can be evicted earlier when the 10-report or 512 MiB limits are reached, and are cleared on server restart. If details are still needed, run a fresh check with the same scope and execution authorization. Report retrieval failures explicitly.

## Explain and improve

Report actionable findings with rule, file and line, consequence, and concrete improvement. Keep CQC scores separate by family and file or class. **10 is the desired score.** Keep incomplete assessments visible and explain any blocker that matters to the requested review. Report unsupported languages as unanalyzed.

A review-only request produces findings without edits. Apply improvements when requested, preserve intended behavior, and stay within the requested scope. Run appropriate existing tests under the user's execution authorization, then repeat CQC checks for the affected files and relevant families. Stop when requested improvements are verified or a concrete blocker remains.

Summarize what changed, checks and tests run, remaining findings, and verification limitations. Distinguish observed results from advice and unverified assumptions.
