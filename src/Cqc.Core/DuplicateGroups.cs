using System.Text;

namespace Cqc.Core;

/// <summary>Groups matching bodies and attributes each shared body to its compilation contexts.</summary>
internal static class DuplicateGroups
{
    private sealed record Component(string Key, int Size, StructuralExecutable[] Members, double Minimum);

    internal static IEnumerable<LocatedFinding> Find(StructuralExecutable[] eligible, double threshold, CancellationToken token)
    {
        var variants = eligible.GroupBy(VariantKey).ToDictionary(group => group.First().Id, group => group.ToArray(), StringComparer.Ordinal);
        var representatives = variants.Values.Select(group => group[0]).ToArray();
        var matches = new DuplicateCandidates(representatives, token).Matches(threshold).ToArray();
        var components = MatchedComponents(variants, matches);
        return components.GroupBy(component => component.Key, StringComparer.Ordinal).Select(GroupFinding);
    }

    private static IEnumerable<Component> MatchedComponents(
        Dictionary<string, StructuralExecutable[]> variants, DuplicateMatch[] matches)
    {
        var links = matches.Select(match => (match.Left.Id, match.Right.Id));
        var groups = GraphAlgorithms.Components(variants.Keys, links, false).Where(group => group.Length > 1).ToArray();
        var owners = groups.SelectMany((group, index) => group.Select(id => (id, index)))
            .ToDictionary(entry => entry.id, entry => entry.index, StringComparer.Ordinal);
        var minimums = matches.GroupBy(match => owners[match.Left.Id])
            .ToDictionary(group => group.Key, group => group.Min(match => match.Similarity));
        return groups.Select((group, index) => CreateComponent(group.SelectMany(id => variants[id]).ToArray(), minimums[index]));
    }

    private static Component CreateComponent(StructuralExecutable[] members, double minimum)
    {
        if (members.All(member => member.SourceIdentity is null))
            return new(string.Join("|", members.Select(member => member.Id)), members.Length, members, minimum);
        var sites = members.Select(member => member.SourceIdentity is { } source ? $"source:{source}" : $"fact:{member.Id}")
            .Distinct(StringComparer.Ordinal).Order(StringComparer.Ordinal).ToArray();
        return new("shared:" + EncodeItems(sites), sites.Length, members, minimum);
    }

    private static (string Language, string? Source, string Variant) VariantKey(StructuralExecutable executable) =>
        (executable.Language, executable.SourceIdentity, executable.SourceIdentity is null ? executable.Id
            : EncodeItems(executable.Fingerprints.Distinct(StringComparer.Ordinal).Order(StringComparer.Ordinal)));

    private static string EncodeItems(IEnumerable<string> items) => string.Concat(items.Select(item =>
        FormattableString.Invariant($"{Encoding.UTF8.GetByteCount(item)}:{item}")));

    private static LocatedFinding GroupFinding(IGrouping<string, Component> group)
    {
        var members = group.SelectMany(component => component.Members).ToArray();
        var kind = members.All(executable => executable.IsMethod) ? "methods" : "executable bodies";
        var size = group.First().Size;
        var minimum = group.Min(component => component.Minimum);
        var finding = RuleContext.Finding(new() { Rule = "duplication.group", Key = group.Key,
            Message = FormattableString.Invariant($"Structural duplicate group with {size} {kind}; minimum qualifying pair similarity {minimum:0.###}."),
            Advice = "Inspect all locations and extract shared behavior only when it improves cohesion; parameterized test cases may be intentional.",
            Entities = members.Select(executable => executable.TypeId), Locations = members.Select(executable => executable.Location) });
        return new(finding, members.Select(executable => new FindingOrigin(executable.TypeId, executable.Location)).ToArray());
    }
}
