using System.Text.Json;
using Cqc.CSharp;
using Xunit;

namespace Cqc.Tests;

public sealed class CSharpCompileMembershipTests
{
    [Fact]
    public async Task ChangedReviewScoresLinkedSourcesInTheirOwningProjects()
    {
        using var workspace = FixtureWorkspace.Empty();
        foreach (var directory in new[] { "Core", "src", "probes" })
            Directory.CreateDirectory(Path.Combine(workspace.Root, directory));
        await WriteProjects(workspace);
        await ChangedScopeTests.Initialize(workspace);
        await ChangedScopeTests.Write(workspace, "src/Rules.cs",
            "#if NET8_0\nclass Rules { int Read() => 1; }\n#endif");
        await ChangedScopeTests.Write(workspace, "probes/Probe.cs",
            "#if DEBUG && NET9_0\nclass Probe { int Read() => 1; }\n#endif");
        var before = workspace.SourceContents();

        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(60));
        await using var client = await McpTests.Connect(timeout.Token);
        var summary = await McpTests.Read(client, "check_uncommitted_changes_quality",
            new { projectRoot = workspace.Root }, timeout.Token);
        var report = await McpTests.Raw(client, McpTests.ReportId(summary), timeout.Token);
        Assert.Equal(2, summary.GetProperty("fileCount").GetInt32());
        AssertScore(report, "src/Rules.cs");
        AssertScore(report, "probes/Probe.cs");
        Assert.Equal(before, workspace.SourceContents());
        Assert.Empty(Directory.GetDirectories(workspace.Root, "obj", SearchOption.AllDirectories));
        Assert.False(Directory.Exists(Path.Combine(workspace.Root, ".cqc")));
    }

    [Fact]
    public async Task UncertainClaimsRemainScopedAlongsideDefiniteClaims()
    {
        using var workspace = FixtureWorkspace.Empty();
        Directory.CreateDirectory(Path.Combine(workspace.Root, "Linked"));
        await ChangedScopeTests.Write(workspace, "App.csproj", """
            <Project Sdk="Microsoft.NET.Sdk">
              <PropertyGroup><TargetFramework>net8.0</TargetFramework></PropertyGroup>
              <ItemGroup>
                <Compile Remove="Excluded.cs" />
                <Compile Include="Excluded.cs" Condition="'$(UnknownProfile)' == 'true'" />
              </ItemGroup>
              <ItemGroup Condition="'$(Configuration)' == 'Release'">
                <PackageReference Include="xunit" Version="2.9.3" />
              </ItemGroup>
            </Project>
            """);
        await ChangedScopeTests.Write(workspace, "Linked/Linked.csproj", """
            <Project Sdk="Microsoft.NET.Sdk">
              <PropertyGroup>
                <TargetFramework>net8.0</TargetFramework>
                <EnableDefaultItems>false</EnableDefaultItems>
              </PropertyGroup>
              <ItemGroup>
                <Compile Include="../*.cs" Exclude="../Healthy.cs;../Excluded.cs;../UnknownExclude.cs" />
                <Compile Include="../UnknownExclude.cs" Exclude="$(DynamicExcludes)" />
                <Compile Remove="../Ignored.cs" />
              </ItemGroup>
            </Project>
            """);
        await ChangedScopeTests.Write(workspace, "Healthy.cs", "class Healthy { int Read() => 1; }");
        await ChangedScopeTests.Write(workspace, "Conflict.cs", "class Conflict { int Read() => 1; }");
        await ChangedScopeTests.Write(workspace, "Excluded.cs", "class Excluded { int Read() => 1; }");
        await ChangedScopeTests.Write(workspace, "Ignored.cs", "class Ignored { int Read() => 1; }");
        await ChangedScopeTests.Write(workspace, "UnknownExclude.cs", "class UnknownExclude { int Read() => 1; }");
        await ChangedScopeTests.Write(workspace, "Linked/Disabled.cs", "class Disabled { int Read() => 1; }");

        var facts = await new CSharpAnalyzer().AnalyzeAsync((await workspace.Discover()) with { SourceOnly = true }, default);
        Assert.Equal(new[] { "Conflict.cs", "Conflict.cs", "Healthy.cs", "Ignored.cs", "UnknownExclude.cs" },
            facts.Types.Select(type => type.Location.File));
        Assert.All(facts.Types, type =>
        {
            Assert.True(type.Evidence?.Syntax);
            Assert.False(type.IsTest);
        });
        Assert.Collection(facts.SyntaxGaps,
            gap => AssertGap("Excluded.cs", "determine Compile membership", gap),
            gap => AssertGap("UnknownExclude.cs", "determine Compile membership", gap));
        var shared = facts.Methods.Where(method => method.Location.File == "Conflict.cs").ToArray();
        Assert.Equal(2, shared.Length);
        Assert.NotEqual(shared[0].TypeId, shared[1].TypeId);
        Assert.Equal(shared[0].SourceIdentity, shared[1].SourceIdentity);
        Assert.NotNull(shared[0].SourceIdentity);
        Assert.Null(Assert.Single(facts.Methods, method => method.Location.File == "UnknownExclude.cs").SourceIdentity);
    }

    [Fact]
    public async Task LinkedFilesShareEqualSyntaxTreesAndRetainProjectSpecificDeclarations()
    {
        using var workspace = FixtureWorkspace.Empty();
        foreach (var (name, defines, isTest) in new[] { ("One", "", false), ("Two", "", true), ("Three", "VARIANT", false) })
        {
            Directory.CreateDirectory(Path.Combine(workspace.Root, name));
            await ChangedScopeTests.Write(workspace, $"{name}/{name}.csproj", $$"""
                <Project Sdk="Microsoft.NET.Sdk">
                  <PropertyGroup>
                    <TargetFramework>net8.0</TargetFramework>
                    <DefineConstants>{{defines}}</DefineConstants>
                    <IsTestProject>{{isTest}}</IsTestProject>
                  </PropertyGroup>
                  <ItemGroup><Compile Include="../Shared.cs" Link="Shared.cs" /></ItemGroup>
                </Project>
                """);
        }
        await ChangedScopeTests.Write(workspace, "Shared.cs", """
            partial class Shared
            {
                int First() => 1; int Second() => 2;
            #if VARIANT
                [System.Obsolete]
                static
            #endif
                int Branch() =>
            #if VARIANT
                    true ? 0 : 1;
            #else
                    1;
            #endif
            }
            """);
        await ChangedScopeTests.Write(workspace, "One/Part.cs", "partial class Shared { int Local() => 1; }");
        var snapshot = (await workspace.Discover()) with { SourceOnly = true };

        var sources = await SourceParsing.ReadAsync(snapshot, default);
        var one = Assert.Single(sources.Projects, project => project.Path == "One/One.csproj");
        var two = Assert.Single(sources.Projects, project => project.Path == "Two/Two.csproj");
        var three = Assert.Single(sources.Projects, project => project.Path == "Three/Three.csproj");
        var tree = Assert.Single(one.Trees, item => item.FilePath == "Shared.cs");
        Assert.Same(tree, Assert.Single(two.Trees));
        Assert.NotSame(tree, Assert.Single(three.Trees));

        var facts = await new CSharpAnalyzer().AnalyzeAsync(snapshot, default);
        Assert.Empty(facts.SyntaxGaps);
        Assert.True(Assert.Single(facts.Types, type => type.ContextId == two.ContextId).IsTest);
        var local = Assert.Single(facts.Methods, method => method.Location.File == "One/Part.cs");
        Assert.Equal(local.TypeId, Assert.Single(facts.Types, type => type.ContextId == one.ContextId && type.Location.File == "Shared.cs").Id);
        var methods = facts.Methods.Where(method => method.Location.File == "Shared.cs").ToLookup(method => method.SourceIdentity);
        Assert.Equal(3, methods.Count);
        Assert.All(methods, instances => Assert.Equal(3, instances.Count()));
        Assert.Equal(new[] { 1, 1, 2 }, Assert.Single(methods, instances => instances.Any(method => method.Complexity == 2))
            .Select(method => method.Complexity).Order());
    }

    [Theory]
    [InlineData("WriteArchitectureReferencePaths", "ArchitectureReference", true)]
    [InlineData("WriteArchitectureReferencePaths", "Compile", false)]
    [InlineData("WriteArchitectureReferencePaths", "ProjectReference", false)]
    [InlineData("CoreCompile", "ArchitectureReference", false)]
    public async Task StaticReviewDistinguishesOutputOnlyTargetsFromCompileChanges(string target, string itemName, bool complete)
    {
        using var workspace = FixtureWorkspace.Empty();
        await ChangedScopeTests.Write(workspace, "App.csproj", $$"""
            <Project Sdk="Microsoft.NET.Sdk">
              <PropertyGroup><TargetFramework>net8.0</TargetFramework></PropertyGroup>
              <Target Name="{{target}}" AfterTargets="CopyFilesToOutputDirectory">
                <ItemGroup>
                  <{{itemName}} Include="@(ReferencePath)" Condition="'%(ReferencePath.FrameworkReferenceName)' == 'Microsoft.NETCore.App'" />
                </ItemGroup>
                <WriteLinesToFile File="$(OutDir)references.txt" Lines="@({{itemName}}->'%(FullPath)')"
                                  Overwrite="true" WriteOnlyWhenDifferent="true" />
              </Target>
            </Project>
            """);
        await ChangedScopeTests.Write(workspace, "App.cs", "class App { int Read() => 1; }");

        var facts = await new CSharpAnalyzer().AnalyzeAsync((await workspace.Discover()) with { SourceOnly = true }, default);
        Assert.Equal(complete, Assert.Single(facts.Types).Evidence?.Syntax);
        Assert.Equal(!complete, facts.SyntaxGaps.Any(gap => gap.Code == "csharp.compile_configuration"));
    }

    private static void AssertGap(string path, string message, Cqc.Core.SyntaxGap gap)
    {
        Assert.Equal(path, gap.File);
        Assert.Equal("csharp.compile_configuration", gap.Code);
        Assert.Contains(message, gap.Message);
        Assert.True(gap.UnknownEntities);
    }

    private static async Task WriteProjects(FixtureWorkspace workspace)
    {
        await ChangedScopeTests.Write(workspace, "App.csproj", """
            <Project Sdk="Godot.NET.Sdk/4.7.2">
              <PropertyGroup>
                <TargetFramework>net9.0</TargetFramework>
                <TargetFramework Condition="'$(GodotTargetPlatform)' == 'android'">net10.0</TargetFramework>
              </PropertyGroup>
              <ItemGroup>
                <Compile Remove="src/**/*.cs;probes/**/*.cs" />
              </ItemGroup>
              <ItemGroup Condition="'$(PresentationProbe)' == 'true' Or '$(Configuration)' == 'Debug'">
                <Compile Include="probes/**/*.cs" />
              </ItemGroup>
            </Project>
            """);
        await ChangedScopeTests.Write(workspace, "Core/Core.csproj", """
            <Project Sdk="Microsoft.NET.Sdk">
              <PropertyGroup>
                <TargetFramework>net8.0</TargetFramework>
                <EnableDefaultCompileItems>false</EnableDefaultCompileItems>
              </PropertyGroup>
              <ItemGroup>
                <Compile Include="../src/**/*.cs" Link="src/%(RecursiveDir)%(Filename)%(Extension)" />
              </ItemGroup>
            </Project>
            """);
    }

    private static void AssertScore(JsonElement report, string path)
    {
        var code = Assert.Single(report.GetProperty("results").EnumerateArray(),
            family => family.GetProperty("family").GetString() == "code");
        var file = Assert.Single(code.GetProperty("entities").EnumerateArray(),
            entity => entity.GetProperty("entityId").GetString() == "file:" + path);
        Assert.Equal(10, file.GetProperty("staticComplexity").GetProperty("score").GetDouble());
    }
}
