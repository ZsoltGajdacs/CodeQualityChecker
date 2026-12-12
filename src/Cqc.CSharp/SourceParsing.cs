using Cqc.Core;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Cqc.CSharp;

internal sealed record ParsedProject(string Path, SourceOptions Options, SyntaxTree[] Trees, SyntaxTree? Imports)
{
    public string ContextId => "csharp:" + Path;
    public IReadOnlyDictionary<SyntaxTree, TopLevelUnit> TopLevel { get; init; } = new Dictionary<SyntaxTree, TopLevelUnit>();
}

internal sealed record ParsedSources(ParsedProject[] Projects, SyntaxGap[] MembershipGaps, IReadOnlySet<string> SharedFiles);

internal static class SourceParsing
{
    public static async Task<ParsedSources> ReadAsync(ProjectSnapshot snapshot, CancellationToken token)
    {
        var modules = snapshot.Modules.Where(module => CSharpDiscovery.Definition.IsManifest(module.Path) && module.Language == "csharp")
            .ToDictionary(module => module.Path, StringComparer.Ordinal);
        var ownership = new ProjectOwnership(modules.Values);
        var settings = modules.ToDictionary(entry => entry.Key, entry => StaticProjectSettings.Read(snapshot, entry.Value), StringComparer.Ordinal);
        var membership = snapshot.SourceOnly ? SourceMembership.Resolve(snapshot, ownership, settings, token)
            : new(snapshot.Files.Where(CSharpDiscovery.Definition.IsSource)
                .ToLookup(file => ownership.ForFile(file)?.Path ?? ".", StringComparer.Ordinal), [], new HashSet<string>(StringComparer.Ordinal));
        var paths = modules.Keys.Concat(membership.Files.Select(group => group.Key)).Distinct(StringComparer.Ordinal).Order(StringComparer.Ordinal);
        var projects = new List<ParsedProject>();
        var sourceTrees = new SourceTrees(snapshot.Root, membership.SharedFiles, token);
        foreach (var path in paths)
        {
            token.ThrowIfCancellationRequested();
            var module = modules.GetValueOrDefault(path);
            var projectSettings = settings.GetValueOrDefault(path) ?? StaticProjectSettings.Read(snapshot, null);
            var options = SourceOptions.FromSettings(projectSettings, module, !snapshot.SourceOnly && ownership.IsAmbiguous(module));
            var trees = await sourceTrees.ReadAsync(membership.Files[path], options.ParseOptions);
            var imports = options.ImplicitUsings ? ImplicitImports.Create(options.ParseOptions) : null;
            projects.Add(new(path, options, trees, imports) { TopLevel = TopLevelUnit.Discover(trees, token) });
        }
        return new(projects.ToArray(), membership.Gaps, membership.SharedFiles);
    }
}
