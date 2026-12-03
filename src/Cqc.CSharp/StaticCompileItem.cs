using System.Xml.Linq;

namespace Cqc.CSharp;

internal sealed record StaticCompileItem(CompilePaths Paths, bool Include, bool? Condition)
{
    public static List<StaticCompileItem> Read(XDocument document, IReadOnlyDictionary<string, string> properties, List<string> problems)
    {
        var groups = document.Root?.Elements().Where(item => item.Name.LocalName == "ItemGroup") ?? [];
        return groups.SelectMany(group => ReadGroup(group, properties, problems)).ToList();
    }

    private static IEnumerable<StaticCompileItem> ReadGroup(XElement group, IReadOnlyDictionary<string, string> properties, List<string> problems)
    {
        var groupCondition = StaticCompileRules.Condition(group, properties);
        if (groupCondition == false) yield break;
        foreach (var item in group.Elements().Where(item => item.Name.LocalName == "Compile"))
        {
            var condition = groupCondition & StaticCompileRules.Condition(item, properties);
            if (condition == false) continue;
            var operation = ReadItem(item, condition);
            if (operation is not null) yield return operation;
            else problems.Add("Cannot statically evaluate a Compile item with unsupported attributes or metadata.");
        }
    }

    private static StaticCompileItem? ReadItem(XElement item, bool? condition)
    {
        if (!SupportedMetadata(item)) return null;
        var include = item.Attribute("Include")?.Value;
        var remove = item.Attribute("Remove")?.Value;
        var exclude = item.Attribute("Exclude")?.Value;
        return (include, remove, exclude) switch
        {
            (not null, null, _) => new(new(include, exclude ?? ""), true, condition),
            (null, not null, null) => new(new(remove, ""), false, condition),
            _ => null
        };
    }

    private static bool SupportedMetadata(XElement item) =>
        item.Attributes().All(attribute => attribute.Name.LocalName is "Include" or "Exclude" or "Remove" or "Condition" or "Link")
        && item.Elements().All(child => child.Name.LocalName == "Link" && !child.HasElements);
}

internal sealed record CompilePaths(string Pattern, string Exclude);
