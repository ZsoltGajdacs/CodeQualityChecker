using System.Text.Json;
using Cqc.CSharp;
using Cqc.Core;
using Xunit;

namespace Cqc.Tests;

public sealed class CSharpWorkerTests
{
    [Fact]
    public async Task SourceWorkerPreservesSyntaxDiagnosticMessages()
    {
        using var workspace = FixtureWorkspace.Empty();
        await ChangedScopeTests.Write(workspace, "Example.cs", "if () System.Console.WriteLine(123);");
        var snapshot = new ProjectSnapshot(workspace.Root, ["Example.cs"], ["Example.cs"], [], "fingerprint", [])
        {
            SourceOnly = true
        };

        var (exit, response) = await Call(new { schemaVersion = "1", operation = "analyze", snapshot });

        Assert.Equal(0, exit);
        Assert.Equal("1", response.GetProperty("schemaVersion").GetString());
        var gap = Assert.Single(response.GetProperty("result").GetProperty("syntaxGaps").EnumerateArray());
        Assert.StartsWith("CS1525:", gap.GetProperty("workerMessage").GetString());
        Assert.False(gap.GetProperty("unknownEntities").GetBoolean());
        Assert.Contains("<top-level>", gap.GetProperty("typeId").GetString());
        Assert.False(gap.TryGetProperty("message", out _));
    }

    [Fact]
    public async Task SourceOnlySnapshotCannotRunBuildOperation()
    {
        using var workspace = FixtureWorkspace.Empty();
        var snapshot = new ProjectSnapshot(workspace.Root, [], [], [], "fingerprint", []) { SourceOnly = true };
        var runDirectory = Path.Combine(workspace.Root, "build");

        var (exit, response) = await Call(new { schemaVersion = "1", operation = "execute", snapshot, runDirectory });

        Assert.Equal(1, exit);
        Assert.Equal(JsonValueKind.Null, response.GetProperty("result").ValueKind);
        Assert.Equal("Invalid C# worker operation or arguments.", response.GetProperty("error").GetString());
        Assert.False(Directory.Exists(runDirectory));
    }

    [Fact]
    [Trait("Category", "Execution")]
    public async Task McpWorkerPublishesCoverageFromAnExecutedProject()
    {
        using var workspace = FixtureWorkspace.Copy("mixed/csharp");
        using var timeout = new CancellationTokenSource(TimeSpan.FromMinutes(3));
        await using var client = await McpTests.Connect(timeout.Token);

        var summary = await McpTests.Read(client, "check_code_quality_active", new
        {
            projectRoot = workspace.Root,
            timeoutSeconds = 150
        }, timeout.Token);
        var report = await McpTests.Raw(client, McpTests.ReportId(summary), timeout.Token);

        var diagnostics = report.GetProperty("diagnostics").EnumerateArray().ToArray();
        Assert.DoesNotContain(diagnostics, item => item.GetProperty("code").GetString() is
            "execution_failed" or "analyzer_failed" or "coverage_invalid");
        using var evidence = await EvidenceStore.OpenAsync(new(workspace.Root), [], timeout.Token);
        Assert.NotEmpty(EvidenceStore.Read(await File.ReadAllTextAsync(evidence.CoveragePath, timeout.Token)).Methods);
    }

    private static async Task<(int Exit, JsonElement Response)> Call(object payload)
    {
        using var request = new StringReader(JsonSerializer.Serialize(payload, Wire.Json));
        using var response = new StringWriter();
        var exit = await CSharpWorkerProtocol.RunAsync(request, response);
        using var document = JsonDocument.Parse(response.ToString());
        return (exit, document.RootElement.Clone());
    }
}
