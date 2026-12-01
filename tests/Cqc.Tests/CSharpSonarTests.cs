using Cqc.CSharp;
using Xunit;

namespace Cqc.Tests;

public sealed class CSharpSonarTests
{
    [Fact]
    public async Task BundledAnalyzerReturnsSourceLocationsOnlyWhenEnabled()
    {
        using var workspace = FixtureWorkspace.Empty();
        const string source = "public class Example { public bool Check(bool value) => value == true; }";
        await File.WriteAllTextAsync(Path.Combine(workspace.Root, "Selected.cs"), source);
        await File.WriteAllTextAsync(Path.Combine(workspace.Root, "Excluded.cs"), source.Replace("Example", "Another"));
        var snapshot = await workspace.Discover();
        var analyzer = new CSharpAnalyzer();

        var regular = await analyzer.AnalyzeAsync(snapshot, CancellationToken.None);
        var enabled = await analyzer.AnalyzeAsync(snapshot with
        {
            RunSonar = true,
            SelectedFiles = ["Selected.cs"]
        }, CancellationToken.None);

        Assert.Null(regular.Sonar);
        var sonar = Assert.IsType<Core.SonarScan>(enabled.Sonar);
        Assert.Empty(sonar.Diagnostics);
        Assert.All(sonar.Violations, finding => Assert.Equal("Selected.cs", finding.Location.File));
        var violation = Assert.Single(sonar.Violations, finding => finding.Rule == "S1125");
        Assert.Equal(1, violation.Location.StartLine);
        Assert.True(violation.StartColumn > 0);
        Assert.True(violation.EndColumn > violation.StartColumn);
        Assert.Equal(regular.Methods.Select(method => method.Id), enabled.Methods.Select(method => method.Id));
    }
}
