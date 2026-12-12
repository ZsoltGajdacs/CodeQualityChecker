using Cqc.Core;

namespace Cqc.CSharp;

internal sealed record SourceMembership(ILookup<string, string> Files, SyntaxGap[] Gaps, IReadOnlySet<string> SharedFiles)
{
    public static SourceMembership Resolve(ProjectSnapshot snapshot, ProjectOwnership ownership,
        IReadOnlyDictionary<string, StaticProjectSettings> settings, CancellationToken token) =>
        new Resolver(snapshot, ownership, token).Resolve(settings);

    private sealed class Resolver(ProjectSnapshot snapshot, ProjectOwnership ownership, CancellationToken token)
    {
        private readonly string[] files = snapshot.Files.Where(CSharpDiscovery.Definition.IsSource).ToArray();
        private readonly HashSet<string> itemPaths = new(StringComparer.Ordinal);

        internal SourceMembership Resolve(IReadOnlyDictionary<string, StaticProjectSettings> settings)
        {
            var defaults = files.SelectMany(file => ownership.Candidates(file).Select(project => (project.Path, File: file)))
                .ToLookup(item => item.Path, item => item.File, StringComparer.Ordinal);
            var claims = settings.SelectMany(project => ProjectFiles(project, defaults[project.Key]))
                .ToLookup(claim => claim.File, StringComparer.Ordinal);
            return AssignFiles(claims);
        }

        private SourceMembership AssignFiles(ILookup<string, Claim> claims)
        {
            var assignments = new List<(string Project, string File)>();
            var gaps = new List<SyntaxGap>();
            var shared = new HashSet<string>(StringComparer.Ordinal);
            foreach (var file in files)
            {
                token.ThrowIfCancellationRequested();
                if (claims.Contains(file))
                {
                    var definite = claims[file].Where(claim => claim.Included == true).ToArray();
                    assignments.AddRange(definite.Select(claim => (claim.Project, file)));
                    if (definite.Length > 1) shared.Add(file);
                    if (UnresolvedClaim(file, claims[file]) is { } gap) gaps.Add(gap);
                }
                else if (!itemPaths.Contains(file) && ownership.ForFile(file) is null)
                    assignments.Add((".", file));
            }
            return new(assignments.ToLookup(item => item.Project, item => item.File, StringComparer.Ordinal), gaps.ToArray(), shared);
        }

        private IEnumerable<Claim> ProjectFiles(KeyValuePair<string, StaticProjectSettings> project, IEnumerable<string> defaults)
        {
            token.ThrowIfCancellationRequested();
            var directory = Path.GetDirectoryName(Path.Combine(snapshot.Root, project.Key))!;
            var matcher = new CompileFilePatterns(snapshot.Root, directory, files);
            var initial = project.Value.UsesDefaultCompileItems ? defaults : [];
            var membership = initial.ToDictionary(file => file, _ => (bool?)true, StringComparer.Ordinal);
            foreach (var item in project.Value.CompileItems)
                ApplyItem(project.Value, matcher, item, membership);
            return membership.Select(entry => new Claim(entry.Key, project.Key, entry.Value));
        }

        private void ApplyItem(StaticProjectSettings settings, CompileFilePatterns matcher, StaticCompileItem item,
            Dictionary<string, bool?> membership)
        {
            token.ThrowIfCancellationRequested();
            var match = matcher.Match(item);
            if (match.UnsupportedPath)
                settings.Problems.Add("Cannot statically resolve all Compile paths for " + item.Paths.Pattern + ".");
            itemPaths.UnionWith(match.Paths);
            foreach (var file in match.Paths) Apply(membership, match.Condition, item.Include, file);
        }
    }

    private static void Apply(Dictionary<string, bool?> membership, bool? condition, bool include, string file)
    {
        if (condition == true)
        {
            if (include) membership[file] = true;
            else membership.Remove(file);
        }
        else if ((membership.TryGetValue(file, out var included) ? included : false) != include)
        {
            membership[file] = null;
        }
    }

    private static SyntaxGap? UnresolvedClaim(string file, IEnumerable<Claim> claims)
    {
        var unresolved = claims.Where(claim => claim.Included is null).Select(claim => claim.Project).Order(StringComparer.Ordinal).ToArray();
        return unresolved.Length == 0 ? null : new(file, "csharp", null, "csharp.compile_configuration")
        {
            Message = "Cannot statically determine Compile membership in " + string.Join(", ", unresolved) + "."
        };
    }

    private sealed record Claim(string File, string Project, bool? Included);
}
