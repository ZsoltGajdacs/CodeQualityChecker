using System.Xml.Linq;

namespace Cqc.CSharp;

internal static class XunitProject
{
    public static bool IsTestProject(bool hasFrameworkPackage, string? declared) => hasFrameworkPackage || bool.TryParse(declared, out var value) && value;

    public static bool HasPackage(XDocument document) => document.Descendants()
        .Where(node => node.Name.LocalName == "PackageReference")
        .Any(IsFrameworkReference);

    public static bool? StaticPackage(XDocument document, IReadOnlyDictionary<string, string> properties)
    {
        bool? found = false;
        foreach (var group in document.Root?.Elements().Where(item => item.Name.LocalName == "ItemGroup") ?? [])
        {
            var groupCondition = StaticCompileRules.Condition(group, properties);
            foreach (var item in group.Elements().Where(item => item.Name.LocalName == "PackageReference" && IsFrameworkReference(item)))
                found |= groupCondition & StaticCompileRules.Condition(item, properties);
        }
        return found;
    }

    private static bool IsFrameworkReference(XElement item) =>
        IsFrameworkPackage((string?)item.Attribute("Include") ?? (string?)item.Attribute("Update") ?? "");

    private static bool IsFrameworkPackage(string name) => name.Equals("xunit", StringComparison.OrdinalIgnoreCase) ||
        name.Equals("xunit.v3", StringComparison.OrdinalIgnoreCase) || name.StartsWith("xunit.v3.", StringComparison.OrdinalIgnoreCase);
}
