# Evidence and controlled execution

The static tools `check_code_quality` and `check_uncommitted_changes_quality` use source and static project configuration. They bypass cached reference and coverage evidence and publish supported static complexity, duplication, and Git-backed change hotspot assessments. Analysis-only calls to `check_all` and the individual family tools can read matching cached evidence. When evidence is missing, those reports retain available facts and identify the affected assessments. Analysis-only calls never invoke project builds, tests, restores, or MSBuild evaluation. Git handles ignore and changed-file discovery.

Calling `check_code_quality_active` or `check_uncommitted_changes_quality_active` permits running project-controlled Maven/.NET commands and restores. Configurable execution tools such as `check_all` use `execute: true`. Builds and tests run in the checkout and use the build tool’s normal incremental behavior. CQC keeps raw reports and collection files in a temporary run directory. It stages coverage and reference manifests together and replaces `.cqc/evidence-v1.zip` in one operation. A failed or canceled publication preserves the previous bundle. Normal build outputs remain available for the next run.

The two active reviews and execution-enabled `check_all` run the bundled C# and TypeScript/React SonarSource rules available for the selected files. CQC uses existing compiler context when available. The analyzers run locally without a service, login, package download, or source upload. Maven and .NET restores use their normal dependency sources when those tools run.

Page the `sonar` family with `get_report_page` and `section: "findings"`. Each result includes the native rule ID, message, severity, and repository-relative locations. The findings carry zero score deduction. An uncommitted review includes findings whose primary location overlaps added or edited lines. New files are included in full. An incomplete Sonar family includes diagnostic details about the unavailable rules or context.

The Java integration runs Maven tests and captures module-specific main/test resolution metadata. It reuses a JaCoCo agent that the project schedules before Surefire, or adds a fallback agent for modules without one. CQC generates a module-owned report with the selected plugin version and fresh, run-specific execution data. Skipped instrumentation, ambiguous data ownership, and unavailable reports leave the affected coverage incomplete. For each build root it prefers the nearest Maven Wrapper within the project root, otherwise it uses Maven on `PATH`; a broken wrapper is reported rather than bypassed. Nested declared reactor modules run with their aggregator, while independent projects run separately. Wrapper configuration is part of the source fingerprint. The .NET integration runs VSTest with pinned Coverlet collector and obtains resolved references through explicit MSBuild evaluation. A Java SDK and either a working wrapper or host Maven are required for Maven execution; toolchain discovery does not install them. Projects with incompatible test platforms, missing dependencies, or unsupported integrations report failures and incomplete scores.

Project-controlled restores, builds, and tests can modify the checkout, including source or configuration if the project tooling rewrites them. Network access can be used by Maven/NuGet restores through their normal configured repositories.

For JaCoCo agents 0.8.14 and 0.8.15, CQC also merges probes from downstream Surefire tests in the same reactor when the evaluated classpath and compiled bytes establish a unique production owner. A module can receive coverage solely from downstream tests. CQC keeps valid local coverage when downstream probes are incompatible or ownership is ambiguous.

TypeScript dependency checks read static `tsconfig` configuration, local package metadata, and installed declarations. They skip package installation, project scripts, and code emission. A missing or ambiguous project context, unresolved import, or nonliteral dynamic import leaves affected dependency assessments incomplete. Static complexity and duplication can still be assessed when their syntax evidence is complete. TypeScript participates in analysis only, including when Java or C# execution is authorized in the same request.

Builds that generate source or build metadata outside the standard output directories should put those files in a dedicated ignored directory or exclude that directory in CQC configuration. Files discovered as source or build inputs are fingerprinted before and after execution.

## Coverage provenance

The bundle contains `coverage.json`, a JSON `CoverageEvidence` object with:

- Schema version `"2"`.
- Source fingerprint covering source files and recognized build inputs.
- Effective configuration fingerprint.
- Successful execution status and collected tool versions.
- Per-method coverage counters: covered/total branches and covered/total executable lines.

The counters must have valid nonnegative bounds and unique, exact method identities. The production scorer requires evidence for every analyzed production method and returns covered/total branch and line counters alongside the derived coverage fraction. Source/configuration mismatches, failed execution, missing methods, invalid counters, and unsupported schema versions prevent affected scores. Branchless methods require executable-line evidence.

Coverage mapping preserves overload identities. Java generic signatures use erased coverage aliases. C# matches OpenCover modules to production outputs, then matches methods within the owning project using their native signature or unambiguous source points. Complementary OpenCover branch and line points from multiple test-project reports are unioned before calculating counters. Ambiguous entries leave coverage unavailable.

C# evidence records the method identity version alongside tool versions. Older C# counters require explicit execution to refresh them. Current Java counters in the same evidence file can still be reused. During evidence-aware analysis, the C# adapter checks the source fingerprint and assembly hashes in the `csharp-references.json` manifest from the same bundle. It can also read local NuGet asset metadata. A legacy manifest, missing assembly, or changed assembly produces a diagnostic. Projects targeting a different framework from the CQC host need captured references for verified semantic assessments.

`reportPath` lets `check_all` and the individual family tools read a standalone CQC coverage JSON file. Extract `coverage.json` from the bundle if another tool needs the JSON directly. When no bundle exists, CQC can still read existing flat coverage and reference files under `.cqc/`. Directly supplying a raw coverage XML file does not establish its source provenance. Keep CQC artifacts together with their original source and configuration. Changes require recollection.

The server rechecks fingerprints after execution and analysis. Concurrent input changes invalidate evidence. Calls for the same checkout are serialized within one server process. Request cancellation and the configured timeout propagate to language workers and project processes. A timeout or cancellation during collection terminates the process tree before evidence is published.

Do not treat an empty result as a verified clean project without checking statuses and diagnostics. `notApplicable` means the family has no recognized applicable entities; `incomplete` means evidence or analysis is insufficient. A 10 is emitted only for a complete applicable assessment with no scored findings.

## Module context provenance (schema 3)

The bundled Maven metadata collector observes evaluated projects during explicit execution. Main and test contexts retain evaluated source roots, ordered classpaths, and reactor ownership. The worker reads JARs and class directories from their existing locations. Generated bytecode supports resolution while scores cover authored sources. Reuse checks the source fingerprint and each referenced artifact hash.

The bundle’s `java-contexts.json` records the classpath per context, so unrelated modules can use different dependency versions. For evidence-aware analysis without verified contexts, the worker supplies best-effort semantic findings and leaves the corresponding scores unavailable. Legacy or stale metadata is rejected with refresh diagnostics. Coverage schema 1 is rejected. The private Java worker uses schema 3 for the dedicated source-only review mode and schema 2 for evidence-aware analysis. Persisted coverage uses schema 2.

After upgrading, run an authorized active check to publish a fresh bundle. You can then manually remove any old `.cqc/references/` directory. If an external rebuild or clean changes the referenced files, run explicit execution again to refresh the manifests.

Main contexts exclude Maven test-scope dependencies. An explicitly declared compile-scope dependency on another module's attached test JAR is visible according to Maven's evaluated classpath; it does not expose the caller's own test sources. Duplicate binary conflicts compare overlapping class definitions, so disjoint main/test artifacts with shared Maven coordinates are valid.
