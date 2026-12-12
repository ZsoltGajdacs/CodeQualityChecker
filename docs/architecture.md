# Architecture and language extension contract

The Rust MCP host uses the official Rust MCP SDK. It owns discovery, scope selection, shared scoring, explicit execution orchestration, evidence publication, and schema-v3 report delivery. It starts Roslyn, JavaParser, and the TypeScript compiler on demand through private JSON worker protocols. The analyzers own language facts and build-specific metadata. Rust runs Maven and normalizes JaCoCo coverage. The Roslyn worker runs .NET builds and normalizes Coverlet coverage.

The processing pipeline is:

1. Validate the request/configuration and discover every supported source/module.
2. Capture source/build-input and configuration fingerprints.
3. Collect pinned local Git history when hotspots are requested. Optionally execute project tools in the checkout and capture reference/coverage evidence.
4. Parse the full repository through each applicable language adapter.
5. Qualify identities with a language prefix and merge immutable facts.
6. Evaluate shared rules with full repository context.
7. Filter reported entities to selected files and return deterministic ordered data.
8. Store the immutable report and its detail indexes outside the target repository, then return a bounded MCP summary.

Repository context remains available for cross-file dependencies, clone groups, helpers, and partial classes when only one file is selected. Method identities include the declaring type and parameter signature. C# identities also include generic method arity and the owning project path when a project owns the source. Partial declarations merge within their owning project and retain their separate source locations.

Uncommitted reviews compare tracked files to the pinned HEAD and treat new files and rename destinations as whole files. The Git adapter batches eligible paths through a temporary index, then verifies the scope again before publishing. The repository index is left intact. Small selections and paths with Git attribute or line-ending conversions use the per-file comparison.

The C# adapter groups files by project and builds a Roslyn compilation for each group. Supported project references link the compilations in dependency order. The symbol identity component maps resolved symbols back to their owning projects so helpers and type edges can cross project boundaries. Loose files use their own context. External reference metadata and incomplete analysis diagnostics are scoped by project.

The TypeScript adapter emits one source-module entity per authored `.ts` or `.tsx` file for complexity, duplication, and dependencies. It also supplies authored class declarations for hotspot scoring. The worker supplies executable ranges and structural fingerprints for functions, components, hooks, class members, nested callbacks, and module-level code. Compiler resolution supplies module edges for imports and re-exports, including type-only imports and literal dynamic imports.

The analysis policy enables Sonar only for execution-enabled aggregate and fixed-scope reviews. C# and TypeScript collect local Sonar findings using the same compilation context as structural analysis. Core filters violations to review scope and publishes a findings-only family. The final snapshot verification covers computations from both analysis paths.

## Rust workspace boundaries

The workspace uses ports and adapters with a functional core.

| Crate | Responsibility | Allowed workspace dependencies |
| --- | --- | --- |
| `cqc-domain` | Pure analysis facts and scoring algorithms | None |
| `cqc-app` | Use cases and discovery, execution, evidence, and report-store interfaces | `cqc-domain` |
| `cqc-adapters` | Filesystem, Git, subprocesses, worker protocols, and storage | `cqc-domain`, `cqc-app` |
| `cqc-mcp` | MCP stdio, schema, request decoding, and response encoding | `cqc-app` |
| `cqc` | Executable and dependency wiring | `cqc-app`, `cqc-adapters`, `cqc-mcp` |

`cqc-domain` uses `no_std` and `alloc` and forbids unsafe code. It takes facts and other inputs explicitly. It has no Cargo dependencies. Tests in `cqc-architecture` check workspace membership and manifest edges, including optional and target-specific entries. They also check domain source and targets for explicit standard-library imports, external source inclusion, symlinks, and build scripts. Local verification runs these tests with `cargo test --workspace --locked` from the repository root.

The differential harness compares all public MCP tools against the .NET reference using the same fixture trees. It checks schemas, structured results, indexed pages, and reconstructed raw reports. The evidence harness also runs real Maven and .NET builds, compares normalized evidence archives, verifies cached reads in both directions, and checks that source edits invalidate scoring evidence.

```sh
python3 scripts/parity-mcp.py "$reference_package" "$rust_package"
python3 scripts/parity-evidence.py "$reference_package" "$rust_package"
```

The .NET host remains available as a reference build for behavioral compatibility and rollback verification. [Distribution build instructions](distribution.md)

## MCP report delivery

Tool handlers delegate to focused components for typed report projections, storage/lifetime management, cursor pagination, and bounded serialization. These components remain in the server; analysis engines and language adapters do not depend on MCP contracts or pagination. Summary projection does not alter scores, findings, diagnostic messages, or original metric values.

Inspection and analysis always return schema-v3 summaries through `structuredContent`; text content is a short explanation. `get_report_page` reads indexed sections of the completed snapshot without parsing the whole report on each request or rerunning analysis. Entity lists omit full metrics, which are available separately. Raw pages reconstruct the complete canonical report JSON and provide a lossless escape hatch for oversized individual records.

The complete serialized tool result, including escaping and text, is limited to 512 KiB. Page boundaries follow both a record limit and the byte budget. IDs are random and cursors are opaque and bound to the report, section, and filters. Published reports have a 60-minute lifetime and limits of 10 reports and 512 MiB including indexes. The store can stage one additional report up to 512 MiB before replacing older reports. A failed or canceled staging operation preserves existing unexpired reports. IDs become invalid after expiry, eviction, or restart. Source-only operations do not create report files in the target repository.

## Add a language module

Declare source extensions, manifests, generated-file suffixes, build inputs, and prerequisites in the Rust discovery adapter. Add worker startup and fact normalization under `cqc-adapters` and dispatch the worker through the application review port. Language modules ship with server releases.

An adapter returns `AnalysisFacts`:

- `TypeFact`: qualified identity, language, declaration location, abstraction/test classification, and completeness (including declarations without methods).
- `ClassDeclarationFact`: production class identity, location, constructor arity, and completeness for hotspot scoring.
- `MethodFact`: overload-safe identity, declaring type, range, complexity, executable lines, test/fixture/parameterized flags, assertions, resolved helper call IDs, normalized fingerprints/node count, completeness, and optional language-specific coverage signature.
- `DependencyFact`: resolved source type relationship and evidence location.
- `Diagnostic`: stable code, actionable message, optional file and language.
- `SemanticComplete`: whether type dependency resolution is complete.

Keep language-specific parsing, symbol resolution, normalization, test-framework recognition, and coverage-name mapping in adapters. Keep score policy, graph traversal, clone grouping, helper accounting, and reporting in shared engines. Do not execute project tools from source-only adapter paths.

Add any supported build and coverage integration at the adapter boundary. The application opens one run directory and collects normalized `MethodCoverage` from the worker or the language-specific report reader. It checks the source fingerprint after execution and again before publication. Source-only review bypasses build tools and evidence loading.

The Java worker reads one `ProjectSnapshot` JSON object from stdin and emits one `AnalysisFacts` object on stdout. Diagnostics belong in the returned facts or stderr. Enum/property naming follows the shared web JSON contract. `CQC_JAVA_WORKER` can override the worker JAR during development; installed packages use `java-worker.jar` beside the host and `runtime/bin/java` before host Java discovery.

The Roslyn worker reads one schema-v1 request from stdin and returns one reply with `schemaVersion`, `result`, and `error`. The `analyze` operation takes a project snapshot, `execute` takes a snapshot and run directory, and `coverage` takes build results and method facts. The worker preserves analyzer-failure flags and internal syntax-gap diagnostic data across the process boundary. These fields are private to the worker and are excluded from public reports.

The TypeScript worker uses facts schema 2. The Rust host lazily starts one reusable TypeScript process, with a private newline-delimited protocol and one request in flight. Each request creates its own workspace, compiler and lint state. Loaded runtimes and libraries can stay warm between requests. The host stops the process after 60 seconds idle, after cancellation, timeout or protocol failure, and at shutdown. The one-shot JSON protocol serves the reference host and requests where a session is busy or fails to start. It also isolates Sonar's React version detection when that mode can load the project's React package. Roslyn and Java continue to use their one-shot worker protocols.

The package places the TypeScript worker under `typescript-worker/` and launches it with `node-runtime/bin/node`. Development uses Node 24 from `PATH` and the worker's locked compiler dependency.

Every new module needs real fixture coverage for identities, language constructs, source ranges, unresolved semantics, test helpers, clone normalization, source-only operation, coverage mapping, cancellation, and repeatability. Unknown constructs and unresolved symbols must produce honest incompleteness rather than a verified score of 10.

## Initial analysis limits

Java compact record constructors and initializer blocks currently produce explicit diagnostics and make their owning type incomplete rather than silently disappearing from a healthy score. Unresolved generated APIs and ambiguous dependency versions also prevent affected complete assessments.

C# source-only analysis resolves compile membership from the discovered repository paths before constructing Roslyn compilations. It starts with nearest-project defaults and reads `EnableDefaultItems`, `EnableDefaultCompileItems`, and ordered `Compile Include`, `Exclude`, and `Remove` items with literal paths and globs. Linked files retain their physical paths and participate in each project with definite membership. The adapter reuses a physical file's text and shares its syntax tree across matching parse options. The static Debug profile starts with unset `GodotTargetPlatform` and `PresentationProbe` and supports quoted equality and inequality, parentheses, and `And`/`Or` in property and compile item conditions.

C# source options recognize static `LangVersion` and `DefineConstants` settings and ordinary DEBUG, TRACE, and target-framework symbols. Unresolved membership, unsupported multi-targeting, imports, and compile-affecting targets produce incomplete assessments within the affected scope. Source-only analysis reads project declarations without executing MSBuild, source generators, or custom tooling. Evidence-aware analysis retains its conservative compile-configuration checks and can collect supported project reference evidence through explicit execution.

The adapter measures authored primary constructors and initializers as structural executable facts. Shared source-only methods and executable facts carry a physical identity for scoring alongside their project-qualified identities. The scorers use the physical identity for findings and clone comparisons, and use the owning project for attribution.

The parsed C# project supplies one inventory of top-level statements for Roslyn compilation setup, diagnostics, and executable collection. Source-only review attributes the entry-point body and its local functions to a file-based structural owner in each project. Authored class and method facts continue to drive hotspot and coverage attribution.

## Determinism

For fixed source/build inputs, configuration, evidence, and tool versions, findings and scored results are reproducible. Paths are repository-relative; output sorting is ordinal; IDs are hashes of rule and entity/group identity. Results include schema/ruleset versions and fingerprints. Deterministic heuristics remain heuristics: recommendations require agent judgment.

## Evidence and responsibility boundaries (ruleset 3)

Adapters extract syntax measurements independently from semantic resolution and attach explicit evidence to facts. Core selects assessment evidence for the requested scope. Each family owns applicability, blockers, and metrics for that selection. Entity reporting renders and orders the resulting class and file scores. `GitHotspotHistory` collects local history before rule evaluation. The hotspot family owns its weighted score and uses the shared entity projection. `CoverageCollection` owns coverage provenance and report conversion. `EvidenceStore` publishes the staged coverage and reference manifests in a single atomic bundle. Static complexity shares complexity finding IDs with the combined assessment.

The Maven metadata extension observes evaluated projects in explicitly authorized Maven builds. The Rust Maven adapter owns invocation and stages ordered manifests that identify the existing binaries by path and hash. The worker separates manifest validation, artifact loading, fallback discovery and conflict detection from parser-context setup. Symbol ownership is canonicalized against reachable module/source-set contexts; explicit qualified names remain available for component patterns. Source-only fallback never establishes verified semantic evidence.
