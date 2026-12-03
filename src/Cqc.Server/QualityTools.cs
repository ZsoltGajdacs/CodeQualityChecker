using System.ComponentModel;
using Cqc.Core;
using Cqc.Server.Reporting;
using ModelContextProtocol.Server;
using ModelContextProtocol.Protocol;

[McpServerToolType]
public sealed class QualityTools(AnalysisService service, ReportStore reports)
{
    private const string ActiveProjectTool = "check_code_quality_active";
    private const string ActiveChangesTool = "check_uncommitted_changes_quality_active";

    [McpServerTool(Name = "inspect_project", UseStructuredContent = true, OutputSchemaType = typeof(ReportSummary)), Description("Detect Java, C#, and TypeScript modules, integrations and prerequisites without executing project code. 10 is the desired score.")]
    public Task<CallToolResult> InspectProject(AnalysisRequest request, CancellationToken cancellationToken) => McpReply.Invoke(async () => await reports.PublishAsync(await service.InspectAsync(request with { Execute = false }, cancellationToken), cancellationToken, request.Scope), cancellationToken);

    [McpServerTool(Name = "check_code_quality", UseStructuredContent = true, OutputSchemaType = typeof(ReportSummary)), Description("Run a source-only review of the whole repository using source, static configuration, and local Git history. Runs no project restores, builds, or tests. Returns a report ID, static complexity, duplication and change hotspot summaries, and diagnostics. 10 is the desired score.")]
    public Task<CallToolResult> CheckCodeQuality(QualityReviewRequest request, CancellationToken cancellationToken)
        => Review(request.ToAnalysisRequest("repository", execute: false), cancellationToken, ActiveProjectTool);

    [McpServerTool(Name = "check_uncommitted_changes_quality", UseStructuredContent = true, OutputSchemaType = typeof(ReportSummary)), Description("Run a source-only review of staged, unstaged, and untracked source using current working-tree contents. Score touched code and review new files and rename destinations in full. Runs no project restores, builds, or tests. Returns a report ID, static complexity, duplication and change hotspot summaries, and scoped diagnostics. 10 is the desired score.")]
    public Task<CallToolResult> CheckUncommittedChangesQuality(QualityReviewRequest request, CancellationToken cancellationToken)
        => Review(request.ToAnalysisRequest("changed", execute: false), cancellationToken, ActiveChangesTool);

    [McpServerTool(Name = ActiveProjectTool, UseStructuredContent = true, OutputSchemaType = typeof(ReportSummary)), Description("Review the whole repository. Runs supported project-controlled Maven and .NET restores, builds, and tests in the checkout to collect evidence. Returns a report ID, available complexity, coverage, dependency, duplication, change hotspot and test-quality assessments, and diagnostics for missing evidence. Includes applicable offline C# and TypeScript/React Sonar findings with zero score deduction. 10 is the desired score.")]
    public Task<CallToolResult> CheckCodeQualityActive(QualityReviewRequest request, CancellationToken cancellationToken)
        => Review(request.ToAnalysisRequest("repository", execute: true), cancellationToken);

    [McpServerTool(Name = ActiveChangesTool, UseStructuredContent = true, OutputSchemaType = typeof(ReportSummary)), Description("Review staged, unstaged, and untracked source using current working-tree contents. Runs supported project-controlled Maven and .NET restores, builds, and tests in the checkout, which may extend beyond the review scope. Returns a report ID, available complexity, coverage, dependency, duplication, change hotspot and test-quality assessments for touched code, and scoped diagnostics for missing evidence. Includes applicable offline C# and TypeScript/React Sonar findings on touched lines with zero score deduction. New files are reviewed in full. 10 is the desired score.")]
    public Task<CallToolResult> CheckUncommittedChangesQualityActive(QualityReviewRequest request, CancellationToken cancellationToken)
        => Review(request.ToAnalysisRequest("changed", execute: true), cancellationToken);

    private Task<CallToolResult> Review(AnalysisRequest request, CancellationToken token, string? activeFollowUpTool = null)
        => McpReply.Invoke(async () => await reports.PublishAsync(
            await service.ReviewAsync(request, token), token, activeFollowUpTool), token);

    [McpServerTool(Name = "check_test_quality", UseStructuredContent = true, OutputSchemaType = typeof(ReportSummary)), Description("JUnit 5/xUnit test structure, assertions and helper complexity with evidence locations. 10 is the desired score. execute=true explicitly permits project builds/tests/restores in the checkout.")]
    public Task<CallToolResult> CheckTestQuality(AnalysisRequest request, CancellationToken cancellationToken) => McpReply.Invoke(async () => await reports.PublishAsync(await service.AnalyzeAsync(request, ["tests"], cancellationToken), cancellationToken), cancellationToken);

    [McpServerTool(Name = "check_duplication", UseStructuredContent = true, OutputSchemaType = typeof(ReportSummary)), Description("Structural duplicate groups within each language using repository context and selected file/class scores. Verified matches can be reported while scores for an incomplete comparison pool are unavailable. 10 is the desired score. execute=true explicitly permits project builds/tests/restores in the checkout.")]
    public Task<CallToolResult> CheckDuplication(AnalysisRequest request, CancellationToken cancellationToken) => McpReply.Invoke(async () => await reports.PublishAsync(await service.AnalyzeAsync(request, ["duplication"], cancellationToken), cancellationToken), cancellationToken);

    [McpServerTool(Name = "check_dependencies", UseStructuredContent = true, OutputSchemaType = typeof(ReportSummary)), Description("Semantic type dependencies, cycles, coupling, and optional component boundaries. Incomplete resolution prevents scoring. Not a package vulnerability scan. 10 is the desired score. execute=true explicitly permits project builds/tests/restores in the checkout.")]
    public Task<CallToolResult> CheckDependencies(AnalysisRequest request, CancellationToken cancellationToken) => McpReply.Invoke(async () => await reports.PublishAsync(await service.AnalyzeAsync(request, ["dependencies"], cancellationToken), cancellationToken), cancellationToken);

    [McpServerTool(Name = "check_hotspots", UseStructuredContent = true, OutputSchemaType = typeof(ReportSummary)), Description("Score change hotspots using local first-parent Git history, class length, and constructor parameter count. Supports repository, path, and changed-file selection. Always source-only. 10 is the desired score.")]
    public Task<CallToolResult> CheckHotspots(HotspotRequest request, CancellationToken cancellationToken) =>
        McpReply.Invoke(async () => await reports.PublishAsync(
            await service.AnalyzeHotspotsAsync(request.ToAnalysisRequest(), cancellationToken), cancellationToken), cancellationToken);

    [McpServerTool(Name = "check_all", UseStructuredContent = true, OutputSchemaType = typeof(ReportSummary)), Description("Run all five scored quality families with shared discovery and parsing. Scores are separate per family and file/class. 10 is the desired score. execute=true permits project builds, tests and restores in the checkout and adds local Sonar findings for selected C# and TypeScript files.")]
    public Task<CallToolResult> CheckAll(AnalysisRequest request, CancellationToken cancellationToken) =>
        McpReply.Invoke(async () => await reports.PublishAsync(
            await service.AnalyzeAllAsync(request, cancellationToken), cancellationToken), cancellationToken);
    [McpServerTool(Name = "get_report_page", UseStructuredContent = true, OutputSchemaType = typeof(ReportPage)), Description("Retrieve immutable report details without rerunning analysis. Sections: files, modules, entities, findings, diagnostics, metrics, prerequisites, raw. Use diagnosticCode to filter diagnostics or prerequisites by exact code. Diagnostic pages show selected-file entries first. Follow nextCursor until null. Raw chunks reconstruct the full JSON report. Reports expire after 60 minutes and can be evicted. 10 is the desired score.")]
    public Task<CallToolResult> GetReportPage(ReportPageRequest request, CancellationToken cancellationToken)
        => McpReply.Invoke(() => reports.ReadPageAsync(request, cancellationToken), cancellationToken);
}
