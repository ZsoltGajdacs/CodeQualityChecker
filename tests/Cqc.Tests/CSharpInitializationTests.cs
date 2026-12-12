using Cqc.CSharp;
using Cqc.Core;
using Xunit;

namespace Cqc.Tests;

public sealed class CSharpInitializationTests
{
    [Fact]
    public async Task MeasuresEachAuthoredInitializerAndPrimaryConstructorBody()
    {
        using var workspace = FixtureWorkspace.Empty();
        await ChangedScopeTests.Write(workspace, "Example.cs", """
            class Parent(int value);
            class Example(bool flag, string value = "default") : Parent(flag ? 1 : 2)
            {
                const int Constant = 0;
                int First = flag ? 1 : 2, Second = 3;
                static string Text = Read() ?? "fallback";
                int Property { get; } = flag ? 3 : 4;
                event System.Action Changed = () => {};
                static string? Read() => null;
            }
            record Data(int Value);
            """);

        var facts = await new CSharpAnalyzer().AnalyzeAsync((await workspace.Discover()) with { SourceOnly = true }, default);

        Assert.All(facts.Types, type => Assert.True(type.Evidence?.Syntax));
        Assert.Empty(facts.SyntaxGaps);
        Assert.Equal(new (string?, int, Location, int?)[]
        {
            ("primary constructor", 1, new("Example.cs", 1, 1), 0),
            ("primary constructor", 2, new("Example.cs", 2, 2), 1),
            ("field initializer", 2, new("Example.cs", 5, 5), 1),
            ("field initializer", 1, new("Example.cs", 5, 5), 1),
            ("field initializer", 2, new("Example.cs", 6, 6), 1),
            ("property initializer", 2, new("Example.cs", 7, 7), 1),
            ("event initializer", 1, new("Example.cs", 8, 8), 1),
            ("primary constructor", 1, new("Example.cs", 11, 11), 0)
        }, facts.Executables.Select(fact => (fact.Kind, fact.Complexity, fact.Location, fact.DuplicationLines)));
        Assert.Equal(8, facts.Executables.Select(fact => fact.Id).Distinct().Count());
        Assert.Empty(facts.Executables[0].Fingerprints);
        Assert.Empty(facts.Executables[^1].Fingerprints);
        Assert.Single(facts.Methods);
    }

    [Theory]
    [InlineData("11", "class", "12.0")]
    [InlineData("11", "struct", "12.0")]
    [InlineData("9", "record class", "10.0")]
    [InlineData("9", "record struct", "10.0")]
    public async Task ConstructorSyntaxRespectsEachProjectLanguageVersion(string language, string type, string minimum)
    {
        using var workspace = FixtureWorkspace.Empty();
        await ChangedScopeTests.Write(workspace, "Example.csproj", $"""
            <Project Sdk="Microsoft.NET.Sdk">
              <PropertyGroup><TargetFramework>net8.0</TargetFramework><LangVersion>{language}</LangVersion></PropertyGroup>
            </Project>
            """);
        await ChangedScopeTests.Write(workspace, "Example.cs", $"{type} Example(int value) {{ }}");

        var facts = await new CSharpAnalyzer().AnalyzeAsync((await workspace.Discover()) with { SourceOnly = true }, default);

        Assert.False(Assert.Single(facts.Types).Evidence?.Syntax);
        Assert.Empty(facts.Executables);
        var gap = Assert.Single(facts.SyntaxGaps, item => item.Construct == "primary constructor");
        Assert.Equal("csharp.parse", gap.Code);
        Assert.Contains("C# " + minimum, gap.Message);
    }

    [Fact]
    public async Task MalformedMemberLeavesASeparateValidInitializerMeasurable()
    {
        using var workspace = FixtureWorkspace.Empty();
        await ChangedScopeTests.Write(workspace, "Example.cs", "class Example { int Good = Read() ?? 1; int Broken = ; }");

        var facts = await new CSharpAnalyzer().AnalyzeAsync((await workspace.Discover()) with { SourceOnly = true }, default);

        Assert.False(Assert.Single(facts.Types).Evidence?.Syntax);
        Assert.Equal(2, Assert.Single(facts.Executables).Complexity);
        Assert.Contains(facts.SyntaxGaps, gap => gap.Code == "csharp.parse");
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task ChangedReviewAppliesInitializerFindingsOnlyWhenTouched(bool touchInitializer)
    {
        using var workspace = FixtureWorkspace.Empty();
        const string baseline = """
            class Example(bool flag)
            {
                int Value { get; } = flag ? 1 : 2;
                int Read() => 3;
            }
            """;
        await ChangedScopeTests.Write(workspace, ".cqc.json", """{"complexityThreshold": 1}""");
        await ChangedScopeTests.Write(workspace, "Example.cs", baseline);
        await ChangedScopeTests.Initialize(workspace);
        var changed = touchInitializer ? baseline.Replace("? 1", "? 4", StringComparison.Ordinal)
            : baseline.Replace("=> 3", "=> 4", StringComparison.Ordinal);
        await ChangedScopeTests.Write(workspace, "Example.cs", changed);

        var result = await new AnalysisService([new CSharpAnalyzer()]).ReviewAsync(new()
        {
            ProjectRoot = workspace.Root, Scope = "changed"
        }, default);

        var code = Assert.Single(result.Results, family => family.Family == "code");
        var file = Assert.Single(code.Entities, entry => entry.Kind == "file");
        Assert.Equal(touchInitializer ? 9 : 10, file.StaticComplexity?.Score);
        if (touchInitializer)
        {
            var finding = Assert.Single(code.Findings);
            Assert.Equal("code.complexity", finding.Rule);
            Assert.Equal(new Location("Example.cs", 3, 3), Assert.Single(finding.Locations));
        }
        else Assert.Empty(code.Findings);
    }

    [Fact]
    public async Task DuplicationIncludesLongInitializationExpressionsAndExcludesShortOnes()
    {
        using var workspace = FixtureWorkspace.Empty();
        const string template = """
            class TYPE(bool flag)
            {
                string Text { get; } = string.Concat(
                    "alpha",
                    flag ? "one" : "two",
                    "omega");
                int Short { get; } = flag ? 1 : 2;
            }
            """;
        await ChangedScopeTests.Write(workspace, ".cqc.json", """{"duplicateMinNodes": 1, "duplicateSimilarity": 1}""");
        await ChangedScopeTests.Write(workspace, "One.cs", template.Replace("TYPE", "One", StringComparison.Ordinal));
        await ChangedScopeTests.Initialize(workspace);
        await ChangedScopeTests.Write(workspace, "Two.cs", template.Replace("TYPE", "Two", StringComparison.Ordinal));

        var result = await new AnalysisService([new CSharpAnalyzer()]).ReviewAsync(new()
        {
            ProjectRoot = workspace.Root, Scope = "changed"
        }, default);

        var duplication = Assert.Single(result.Results, family => family.Family == "duplication");
        var finding = Assert.Single(duplication.Findings);
        Assert.Equal("duplication.group", finding.Rule);
        Assert.Equal(new[] { new Location("One.cs", 3, 6), new Location("Two.cs", 3, 6) }, finding.Locations);
        Assert.Equal(9, Assert.Single(duplication.Entities, entry => entry.Kind == "file").Score);
    }
}
