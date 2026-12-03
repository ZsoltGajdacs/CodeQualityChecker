using System.Text.Json;
using Xunit;

namespace Cqc.Tests;

public sealed class SonarReviewTests
{
    [Fact]
    public async Task ChangedReviewReportsTouchedAndNewViolationsWithStableIds()
    {
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(90));
        using var workspace = FixtureWorkspace.Empty();
        const string baseline = """
            export function existing(input: number) {
                return input - input;
            }
            export function changed(input: number) {
                return input + 1;
            }
            """;
        await ChangedScopeTests.Write(workspace, "tracked.ts", baseline);
        await ChangedScopeTests.Initialize(workspace);
        await ChangedScopeTests.Write(workspace, "tracked.ts",
            baseline.Replace("input + 1", "input - input", StringComparison.Ordinal));
        await ChangedScopeTests.Write(workspace, "added.tsx", """
            export function added(input: number) {
                return input - input;
            }
            """);

        await using var client = await McpTests.Connect(timeout.Token);
        var sourceOnly = await McpTests.Read(client, "check_uncommitted_changes_quality",
            new { projectRoot = workspace.Root }, timeout.Token);
        Assert.DoesNotContain(sourceOnly.GetProperty("families").EnumerateArray(), IsSonar);
        var cached = await McpTests.Read(client, "check_all",
            new { projectRoot = workspace.Root, execute = false }, timeout.Token);
        Assert.DoesNotContain(cached.GetProperty("families").EnumerateArray(), IsSonar);

        var request = new { projectRoot = workspace.Root, execute = true };
        var duplication = await McpTests.Read(client, "check_duplication", request, timeout.Token);
        Assert.DoesNotContain(duplication.GetProperty("families").EnumerateArray(), IsSonar);
        var changed = await McpTests.Read(client, "check_uncommitted_changes_quality_active",
            new { projectRoot = workspace.Root }, timeout.Token);
        var changedPage = await McpTests.Read(client, "get_report_page",
            new { reportId = McpTests.ReportId(changed), section = "findings", family = "sonar" }, timeout.Token);
        var changedViolations = ChangedExpressionViolations(changedPage.GetProperty("items"));
        Assert.Equal([("added.tsx", 2), ("tracked.ts", 5)], changedViolations.Select(Position));

        var repository = await McpTests.Read(client, "check_code_quality_active",
            new { projectRoot = workspace.Root }, timeout.Token);
        Assert.Equal("repository", repository.GetProperty("scope").GetString());
        var raw = await McpTests.Raw(client, McpTests.ReportId(repository), timeout.Token);
        var family = Assert.Single(raw.GetProperty("results").EnumerateArray(), IsSonar);
        Assert.Empty(family.GetProperty("entities").EnumerateArray());
        var repositoryViolations = ChangedExpressionViolations(family.GetProperty("findings"));
        Assert.Equal([("added.tsx", 2), ("tracked.ts", 2), ("tracked.ts", 5)], repositoryViolations.Select(Position));
        Assert.Equal(changedViolations.Select(Id), repositoryViolations.Where(item => Position(item) != ("tracked.ts", 2)).Select(Id));
        Assert.All(changedViolations.Concat(repositoryViolations), finding =>
        {
            Assert.Equal(0, finding.GetProperty("deduction").GetInt32());
            Assert.Equal("error", finding.GetProperty("severity").GetString());
            Assert.True(finding.GetProperty("startColumn").GetInt32() > 0);
        });
    }

    [Fact]
    public async Task RepositoryReviewPublishesNativeCSharpRule()
    {
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(90));
        using var workspace = FixtureWorkspace.Empty();
        await ChangedScopeTests.Write(workspace, "Example.cs", """
            public class Example
            {
                public bool Compare(int input) => input == input;
            }
            """);
        await ChangedScopeTests.Initialize(workspace);
        await using var client = await McpTests.Connect(timeout.Token);
        var summary = await McpTests.Read(client, "check_code_quality_active",
            new { projectRoot = workspace.Root }, timeout.Token);
        var family = Assert.Single(summary.GetProperty("families").EnumerateArray(), IsSonar);
        Assert.True(family.GetProperty("findingCount").GetInt32() > 0);
        Assert.False(family.TryGetProperty("scores", out _));
        var page = await McpTests.Read(client, "get_report_page",
            new { reportId = McpTests.ReportId(summary), section = "findings", family = "sonar" }, timeout.Token);
        var finding = Assert.Single(page.GetProperty("items").EnumerateArray(),
            item => item.GetProperty("rule").GetString() == "S1764");
        Assert.Equal(("Example.cs", 3), Position(finding));
        Assert.Equal(0, finding.GetProperty("deduction").GetInt32());
        Assert.False(string.IsNullOrEmpty(finding.GetProperty("severity").GetString()));
    }

    private static bool IsSonar(JsonElement family) => family.GetProperty("family").GetString() == "sonar";
    private static string? Id(JsonElement finding) => finding.GetProperty("id").GetString();
    private static JsonElement[] ChangedExpressionViolations(JsonElement findings) => findings.EnumerateArray()
        .Where(finding => finding.GetProperty("rule").GetString() == "sonarjs/no-identical-expressions").ToArray();

    private static (string?, int) Position(JsonElement finding)
    {
        var location = finding.GetProperty("locations")[0];
        return (location.GetProperty("file").GetString(), location.GetProperty("startLine").GetInt32());
    }
}
