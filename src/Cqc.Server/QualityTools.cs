using System.ComponentModel;
using Cqc.Core;
using Cqc.Server.Reporting;
using ModelContextProtocol.Server;
using ModelContextProtocol.Protocol;

[McpServerToolType]
public sealed class QualityTools(AnalysisService service, ReportStore reports)
{
    [McpServerTool(Name = "inspect_project", UseStructuredContent = true, OutputSchemaType = typeof(ReportSummary)), Description("Detect Java, C#, and TypeScript modules, integrations and prerequisites without executing project code. 10 is the desired score.")]
    public Task<CallToolResult> InspectProject(AnalysisRequest request, CancellationToken cancellationToken) => McpReply.Invoke(async () => await reports.PublishAsync(await service.InspectAsync(request with { Execute = false }, cancellationToken), cancellationToken, request.Scope), cancellationToken);

    [McpServerTool(Name = "check_code_quality", UseStructuredContent = true, OutputSchemaType = typeof(ReportSummary)), Description("Review the whole repository. Source-only by default, with static complexity, structural duplication, and Git-backed change hotspots. 10 is the desired score. execute=true permits project-controlled builds and tests in the checkout and adds local Sonar findings for C# and TypeScript.")]
    public Task<CallToolResult> CheckCodeQuality(QualityReviewRequest request, CancellationToken cancellationToken)
        => Review(request, "repository", cancellationToken);

    [McpServerTool(Name = "check_uncommitted_changes_quality", UseStructuredContent = true, OutputSchemaType = typeof(ReportSummary)), Description("Score Git-touched methods and other source locations using current working-tree contents and repository context. Review new files in full. Source-only by default, with scored and unscored production file counts and diagnostics by scope. 10 is the desired score. execute=true permits project-controlled builds and tests in the checkout and adds local Sonar findings on touched C# and TypeScript lines.")]
    public Task<CallToolResult> CheckUncommittedChangesQuality(QualityReviewRequest request, CancellationToken cancellationToken)
        => Review(request, "changed", cancellationToken);

    private Task<CallToolResult> Review(QualityReviewRequest request, string scope, CancellationToken token)
        => McpReply.Invoke(async () => await reports.PublishAsync(
            await service.ReviewAsync(request.ForScope(scope), token), token), token);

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
