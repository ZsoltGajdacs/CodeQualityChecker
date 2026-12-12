using Cqc.CSharp;
using Cqc.Core;
using Xunit;

namespace Cqc.Tests;

public sealed class CSharpTopLevelTests
{
    [Theory]
    [InlineData(true, 1, 3)]
    [InlineData(false, 5, 2)]
    public async Task ChangedReviewScoresTheTouchedEntryPointOrFollowingType(bool touchEntry, int line, int complexity)
    {
        using var workspace = FixtureWorkspace.Empty();
        const string baseline = """
            if (args.Length > 0 && args[0] == "first")
                System.Console.WriteLine(1);

            class Choice {
                int Read(bool flag) => flag ? 1 : 2;
            }
            """;
        await ChangedScopeTests.Write(workspace, ".cqc.json", """{"complexityThreshold": 1}""");
        await ChangedScopeTests.Write(workspace, "Program.cs", baseline);
        await ChangedScopeTests.Initialize(workspace);
        await ChangedScopeTests.Write(workspace, "Program.cs", touchEntry
            ? baseline.Replace("first", "second", StringComparison.Ordinal)
            : baseline.Replace("? 1", "? 3", StringComparison.Ordinal));

        var report = await ReviewChanges(workspace);

        var code = Assert.Single(report.Results, result => result.Family == "code");
        Assert.Equal(9, Assert.Single(code.Entities, entry => entry.Kind == "file").StaticComplexity?.Score);
        var finding = Assert.Single(code.Findings);
        Assert.Equal(line, Assert.Single(finding.Locations).StartLine);
        Assert.Contains($"Cyclomatic complexity {complexity} ", finding.Message);
        Assert.DoesNotContain(report.Diagnostics, diagnostic => diagnostic.Code == "csharp.unmodeled_executable");
    }

    [Fact]
    public async Task AnUnchangedEntryPointAllowsDuplicationScoresForChangedCode()
    {
        using var workspace = FixtureWorkspace.Empty();
        await ChangedScopeTests.Write(workspace, "Program.cs", "System.Console.WriteLine(1);");
        await ChangedScopeTests.Initialize(workspace);
        await ChangedScopeTests.Write(workspace, "Choice.cs", "class Choice { int Read() => 3; }");

        var report = await ReviewChanges(workspace);

        var duplication = Assert.Single(report.Results, result => result.Family == "duplication");
        Assert.Equal("complete", duplication.Status);
        Assert.Equal(10, Assert.Single(duplication.Entities, entry => entry.Kind == "file").Score);
    }

    [Theory]
    [InlineData("8", "System.Console.WriteLine(1);\nclass Choice { int Read() => 3; }", "C# 9.0")]
    [InlineData("12", "class Choice { int Read() => 3; }\nSystem.Console.WriteLine(1);", "CS8803:")]
    public async Task InvalidEntryPointPreservesEvidenceForAnAuthoredType(string language, string source, string reason)
    {
        using var workspace = FixtureWorkspace.Empty();
        await ChangedScopeTests.Write(workspace, "Program.csproj", $"""
            <Project Sdk="Microsoft.NET.Sdk">
              <PropertyGroup><TargetFramework>net8.0</TargetFramework><LangVersion>{language}</LangVersion></PropertyGroup>
            </Project>
            """);
        await ChangedScopeTests.Write(workspace, "Program.cs", source);
        await ChangedScopeTests.Initialize(workspace);
        await ChangedScopeTests.Write(workspace, "Program.cs", source.Replace("=> 3", "=> 4", StringComparison.Ordinal));

        var facts = await SourceFacts(workspace);
        var owner = Assert.Single(facts.Types, type => type.QualifiedName == TopLevelUnit.EntryPoint);
        Assert.False(owner.Evidence?.Syntax);
        Assert.Empty(facts.Executables);
        var gap = Assert.Single(facts.SyntaxGaps, item => item.TypeId == owner.Id);
        Assert.False(gap.UnknownEntities);
        Assert.Contains(reason, gap.Message);

        var report = await ReviewChanges(workspace);
        var code = Assert.Single(report.Results, result => result.Family == "code");
        Assert.Equal(10, Assert.Single(code.Entities, entry => entry.Kind == "file").StaticComplexity?.Score);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task EntryPointCardinalityRequiresKnownProjectMembership(bool inProject)
    {
        using var workspace = FixtureWorkspace.Empty();
        if (inProject)
            await ChangedScopeTests.Write(workspace, "Program.csproj", """
                <Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>net8.0</TargetFramework></PropertyGroup></Project>
                """);
        await ChangedScopeTests.Write(workspace, "First.cs", "System.Console.WriteLine(1);");
        await ChangedScopeTests.Write(workspace, "Second.cs", "System.Console.WriteLine(2);");

        var facts = await SourceFacts(workspace);

        Assert.Equal(2, facts.Types.Length);
        Assert.All(facts.Types, type => Assert.Equal(!inProject, type.Evidence?.Syntax));
        Assert.Equal(inProject ? 0 : 2, facts.Executables.Length);
        Assert.Equal(inProject ? 2 : 0, facts.SyntaxGaps.Count(gap => gap.Message?.Contains("CS8802", StringComparison.Ordinal) == true));
    }

    [Fact]
    public async Task MalformedOuterStatementWithholdsAggregateAndPreservesAValidLocalFunction()
    {
        using var workspace = FixtureWorkspace.Empty();
        await ChangedScopeTests.Write(workspace, "Program.cs", """
            if () System.Console.WriteLine(1);
            static int Classify(bool flag) => flag ? 1 : 2;
            """);

        var facts = await SourceFacts(workspace);

        var owner = Assert.Single(facts.Types);
        Assert.False(owner.Evidence?.Syntax);
        Assert.Contains(facts.SyntaxGaps, gap => gap.Code == "csharp.parse" && gap.TypeId == owner.Id && !gap.UnknownEntities);
        var local = Assert.Single(facts.Executables);
        Assert.Equal("top-level local function", local.Kind);
        Assert.Equal(2, local.Complexity);
        Assert.Equal(2, local.Location.StartLine);
    }

    [Fact]
    public async Task EntryPointExcludesLocalFunctionDecisionsAndOnlyLocalsCanBeComparedForClones()
    {
        using var workspace = FixtureWorkspace.Empty();
        const string body = """
            if (args.Length != 0)
            {
                System.Console.WriteLine(1);
                System.Console.WriteLine(2);
                System.Console.WriteLine(3);
            }
            static int Classify(bool flag)
            {
                int result = 0;
                if (flag) result = 1;
                result += 2;
                return result;
            }
            """;
        await ChangedScopeTests.Write(workspace, ".cqc.json", """{"duplicateMinNodes": 1, "duplicateSimilarity": 1}""");
        await ChangedScopeTests.Write(workspace, "First.cs", body);
        await ChangedScopeTests.Initialize(workspace);
        await ChangedScopeTests.Write(workspace, "Second.cs", body);

        var facts = await SourceFacts(workspace);
        var entry = Assert.Single(facts.Executables, fact => fact.Location.File == "First.cs" && fact.Kind == "top-level statements");
        Assert.Equal(2, entry.Complexity);
        Assert.Empty(entry.Fingerprints);
        Assert.Null(entry.DuplicationLines);

        var report = await ReviewChanges(workspace);
        var duplication = Assert.Single(report.Results, result => result.Family == "duplication");
        var clone = Assert.Single(duplication.Findings);
        Assert.Equal(new[] { new Location("First.cs", 7, 13), new Location("Second.cs", 7, 13) }, clone.Locations);
    }

    [Fact]
    public async Task LinkedEntryPointIdentitySurvivesAConditionalFirstStatement()
    {
        using var workspace = FixtureWorkspace.Empty();
        foreach (var (name, symbols) in new[] { ("One", ""), ("Two", "EXTRA") })
        {
            Directory.CreateDirectory(Path.Combine(workspace.Root, name));
            await ChangedScopeTests.Write(workspace, $"{name}/{name}.csproj", $"""
                <Project Sdk="Microsoft.NET.Sdk">
                  <PropertyGroup><TargetFramework>net8.0</TargetFramework><DefineConstants>{symbols}</DefineConstants></PropertyGroup>
                  <ItemGroup><Compile Include="../Shared.cs" /></ItemGroup>
                </Project>
                """);
        }
        await ChangedScopeTests.Write(workspace, "Shared.cs", """
            #if EXTRA
            System.Console.WriteLine(1);
            #endif
            System.Console.WriteLine(Classify(args.Length));
            static int Classify(int count) => count > 0 ? 1 : 0;
            """);

        var facts = await SourceFacts(workspace);
        var entries = facts.Executables.Where(fact => fact.Kind == "top-level statements").ToArray();
        Assert.Equal(new[] { 2, 4 }, entries.Select(fact => fact.Location.StartLine));
        Assert.Equal(2, entries.Select(fact => fact.TypeId).Distinct().Count());
        Assert.NotNull(Assert.Single(entries.Select(fact => fact.SourceIdentity).Distinct()));
        var locals = facts.Executables.Where(fact => fact.Kind == "top-level local function").ToArray();
        Assert.Equal(2, locals.Length);
        Assert.NotNull(Assert.Single(locals.Select(fact => fact.SourceIdentity).Distinct()));
        Assert.NotEqual(entries[0].SourceIdentity, locals[0].SourceIdentity);
    }

    private static async Task<AnalysisFacts> SourceFacts(FixtureWorkspace workspace) =>
        await new CSharpAnalyzer().AnalyzeAsync((await workspace.Discover()) with { SourceOnly = true }, default);

    private static Task<AnalysisResponse> ReviewChanges(FixtureWorkspace workspace) =>
        new AnalysisService([new CSharpAnalyzer()]).ReviewAsync(new()
        {
            ProjectRoot = workspace.Root, Scope = "changed"
        }, default);
}
