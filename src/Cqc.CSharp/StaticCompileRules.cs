using System.Xml.Linq;

namespace Cqc.CSharp;

internal static class StaticCompileRules
{
    private const string CustomBuild = "Custom MSBuild imports or targets may change compilation and are not evaluated by source analysis.";
    private static readonly (Func<XDocument, bool> Applies, string Message)[] Rules =
    [
        (HasConditions, "Conditional MSBuild settings require evaluation; this configuration cannot receive verified scores."),
        (HasCustomBuild, CustomBuild),
        (HasCompileItems, "Custom Compile inclusion/exclusion is not evaluated; analyze a project with default SDK source inclusion.")
    ];

    public static IEnumerable<string> Problems(XDocument document) => Rules.Where(rule => rule.Applies(document)).Select(rule => rule.Message);

    public static IEnumerable<string> SourceOnlyProblems(XDocument document)
    {
        if (document.Descendants().Any(UnsupportedBuildStep))
            yield return CustomBuild;
        if (document.Descendants().Any(node => node.Name.LocalName == "Choose"))
            yield return "MSBuild Choose settings cannot be evaluated statically.";
    }

    public static bool? Condition(XElement item, IReadOnlyDictionary<string, string> properties) =>
        StaticMsBuildCondition.Evaluate(item.Attribute("Condition")?.Value, properties);

    private static bool UnsupportedBuildStep(XElement item) => item.Name.LocalName switch
    {
        "Import" or "UsingTask" => true,
        "Target" => !OutputOnlyTarget(item),
        _ => false
    };

    private static bool OutputOnlyTarget(XElement target)
    {
        if (!IsReferenceListHook(target)) return false;
        var steps = target.Elements().ToArray();
        return steps is [{ Name.LocalName: "ItemGroup", HasAttributes: false } group, { Name.LocalName: "WriteLinesToFile" } output]
            && group.Elements().ToArray() is [var item] && ReferenceList(item) && TextOutput(output);
    }

    private static bool IsReferenceListHook(XElement target) =>
        target.Attribute("Name")?.Value == "WriteArchitectureReferencePaths"
        && target.Attribute("AfterTargets")?.Value == "CopyFilesToOutputDirectory"
        && target.Attributes().All(attribute => attribute.Name.LocalName is "Name" or "AfterTargets");

    private static bool ReferenceList(XElement item) =>
        item.Name.LocalName == "ArchitectureReference"
        && !item.HasElements && item.Attribute("Include")?.Value == "@(ReferencePath)"
        && item.Attributes().All(attribute => attribute.Name.LocalName is "Include" or "Condition");

    private static bool TextOutput(XElement output) =>
        !output.HasElements && OutputPath(output.Attribute("File")?.Value)
        && output.Attribute("Lines")?.Value == "@(ArchitectureReference->'%(FullPath)')"
        && output.Attributes().All(attribute => attribute.Name.LocalName is "File" or "Lines" or "Overwrite" or "WriteOnlyWhenDifferent")
        && BooleanAttribute(output, "Overwrite") && BooleanAttribute(output, "WriteOnlyWhenDifferent");

    private static bool BooleanAttribute(XElement output, string name) =>
        output.Attribute(name)?.Value is null or "true" or "false";

    private static bool OutputPath(string? path)
    {
        const string prefix = "$(OutDir)";
        return path is not null && path.StartsWith(prefix, StringComparison.Ordinal) && Path.GetExtension(path) == ".txt"
            && path[prefix.Length..^4].All(character => char.IsAsciiLetterOrDigit(character) || character is '-' or '_');
    }

    private static bool HasConditions(XDocument document) =>
        document.Descendants().Any(item => item.Attribute("Condition") is not null && !OnlyAffectsProjectReferences(item));

    private static bool OnlyAffectsProjectReferences(XElement item)
    {
        if (item.AncestorsAndSelf().Any(element => element.Name.LocalName == "ProjectReference")) return true;
        return item.Name.LocalName == "ItemGroup" && item.HasElements
            && item.Elements().All(element => element.Name.LocalName == "ProjectReference");
    }
    private static bool HasCustomBuild(XDocument document) => document.Descendants().Any(node => node.Name.LocalName is "Import" or "Target" or "UsingTask");
    private static bool HasCompileItems(XDocument document) => document.Descendants().Any(node => node.Name.LocalName == "Compile" && node.HasAttributes);
}
