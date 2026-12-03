using System.Xml.Linq;
using Cqc.Core;

namespace Cqc.CSharp;

internal sealed class StaticProjectSettings
{
    private bool hasXunitPackage;
    public Dictionary<string, string> Properties { get; } = new(StringComparer.OrdinalIgnoreCase);
    public List<string> Problems { get; } = [];
    public bool IsTestProject => XunitProject.IsTestProject(hasXunitPackage, Properties.GetValueOrDefault("IsTestProject"));
    public StaticProjectReferences ProjectReferences { get; } = new();
    public List<StaticCompileItem> CompileItems { get; } = [];
    public bool UsesDefaultCompileItems => !IsDisabled(Properties.GetValueOrDefault("EnableDefaultItems"))
        && !IsDisabled(Properties.GetValueOrDefault("EnableDefaultCompileItems"));
    private static readonly HashSet<string> Relevant = new(StringComparer.OrdinalIgnoreCase)
        { "LangVersion", "DefineConstants", "TargetFramework", "TargetFrameworks", "ImplicitUsings", "IsTestProject", "Configuration", "DisableImplicitFrameworkDefines", "DisableImplicitConfigurationDefines", "EnableDefaultCompileItems", "EnableDefaultItems", "DefaultItemExcludes", "DefaultExcludesInProjectFolder", "AssemblyName" };

    public static StaticProjectSettings Read(ProjectSnapshot snapshot, ProjectModule? project)
    {
        var root = new DirectoryInfo(snapshot.Root);
        var result = new StaticProjectSettings();
        var file = project is null ? null : new FileInfo(Path.Combine(root.FullName, project.Path));
        var directory = file?.Directory ?? root;
        var documents = result.ReadDocuments(Nearest(root, directory, "Directory.Build.props"), file).ToArray();
        if (snapshot.SourceOnly)
            result.ReadSourceOnly(documents, file is not null);
        else
            foreach (var document in documents) result.ReadEvidenceAware(document);
        if (result.MissingFramework(project))
            result.Problems.Add("No statically declared TargetFramework was found for this SDK project.");
        if (Nearest(root, directory, "Directory.Build.targets") != null)
            result.Problems.Add("Directory.Build.targets can change compilation. Static analysis does not evaluate it; scores remain unavailable.");
        return result;
    }

    private bool MissingFramework(ProjectModule? project) => project != null &&
        !Properties.Keys.Any(key => key is "TargetFramework" or "TargetFrameworks");

    private static FileInfo? Nearest(DirectoryInfo root, DirectoryInfo directory, string name)
    {
        for (var current = directory; current != null && IsWithin(root, current); current = current.Parent)
        {
            var file = new FileInfo(Path.Combine(current.FullName, name));
            if (file.Exists) return file;
        }
        return null;
    }

    private static bool IsWithin(DirectoryInfo root, DirectoryInfo directory) => directory.FullName == root.FullName ||
        directory.FullName.StartsWith(Path.TrimEndingDirectorySeparator(root.FullName) + Path.DirectorySeparatorChar, StringComparison.Ordinal);

    private IEnumerable<XDocument> ReadDocuments(params FileInfo?[] files)
    {
        foreach (var file in files.OfType<FileInfo>())
        {
            XDocument document;
            try { document = XDocument.Load(file.FullName); }
            catch (System.Xml.XmlException)
            {
                Problems.Add("Invalid project/property XML: " + file.Name);
                continue;
            }
            yield return document;
        }
    }

    private void ReadEvidenceAware(XDocument document)
    {
        Problems.AddRange(StaticCompileRules.Problems(document));
        hasXunitPackage |= XunitProject.HasPackage(document);
        foreach (var property in document.Descendants().Where(x => Relevant.Contains(x.Name.LocalName)))
            ApplyEvidenceProperty(property);
        ProjectReferences.Read(document);
    }

    private void ReadSourceOnly(XDocument[] documents, bool hasProject)
    {
        Properties["Configuration"] = "Debug";
        Properties["GodotTargetPlatform"] = "";
        Properties["PresentationProbe"] = "";
        foreach (var document in documents)
        {
            Problems.AddRange(StaticCompileRules.SourceOnlyProblems(document));
            ReadSourceProperties(document);
        }
        foreach (var document in documents) CompileItems.AddRange(StaticCompileItem.Read(document, Properties, Problems));
        if (!hasProject && CompileItems.Count > 0) Problems.Add("Compile items in Directory.Build.props require a project.");

        var testPackage = documents.Aggregate<XDocument, bool?>(false, (found, document) => found | XunitProject.StaticPackage(document, Properties));
        hasXunitPackage = testPackage == true;
        if (testPackage is null && !IsTestProject)
            Problems.Add("Cannot statically evaluate the condition for an xUnit package reference.");
    }

    private void ReadSourceProperties(XDocument document)
    {
        foreach (var group in document.Root?.Elements().Where(item => item.Name.LocalName == "PropertyGroup") ?? [])
            ReadPropertyGroup(group);
    }

    private void ReadPropertyGroup(XElement group)
    {
        var applies = StaticCompileRules.Condition(group, Properties);
        if (applies == false) return;
        foreach (var property in group.Elements())
        {
            // Group conditions are evaluated once, while property conditions see preceding assignments.
            var condition = applies & StaticCompileRules.Condition(property, Properties);
            if (condition == true) ApplySourceProperty(property);
            if (condition is null) Forget(property, "the condition for ");
        }
    }

    private void ApplySourceProperty(XElement property)
    {
        var setting = ReadProperty(property);
        if (!setting.IsLiteral || property.HasElements)
        {
            Forget(property, "");
            return;
        }

        Properties[setting.Name] = setting.Value;
        if (setting.FindSourceProblem() is { } problem) Problems.Add(problem);
    }

    private void Forget(XElement property, string detail)
    {
        var name = property.Name.LocalName;
        Properties.Remove(name);
        if (Relevant.Contains(name)) Problems.Add("Cannot statically evaluate " + detail + name + ".");
    }

    private const string CustomDefaults = "Custom default source inclusion/exclusion cannot receive verified scores.";
    private const string DebugOnly = "Only the static default Debug compilation configuration is supported for verified scores.";

    private void ApplyEvidenceProperty(XElement property)
    {
        var setting = ReadProperty(property);
        if (setting.HasEvidenceExpression) Problems.Add("Cannot statically evaluate " + setting.Name + " expressions.");
        if (setting.ChangesSourceInclusion()) Problems.Add(CustomDefaults);
        if (setting.Name == "Configuration" && !setting.IsDebug) Problems.Add(DebugOnly);
        Properties[setting.Name] = setting.Value;
    }

    private ProjectProperty ReadProperty(XElement property)
    {
        var value = property.Value.Trim();
        var name = property.Name.LocalName;
        return new(name, name == "DefineConstants"
            ? value.Replace("$(DefineConstants)", Properties.GetValueOrDefault("DefineConstants", "DEBUG;TRACE"), StringComparison.OrdinalIgnoreCase)
            : value);
    }

    private static bool IsDisabled(string? value) => string.Equals(value, "false", StringComparison.OrdinalIgnoreCase);

    private readonly struct ProjectProperty
    {
        public ProjectProperty(string name, string value)
        {
            Name = name;
            Value = value;
        }

        public string Name { get; }
        public string Value { get; }
        public bool IsLiteral => Value.IndexOfAny(['$', '@', '%']) < 0;
        public bool IsDebug => Value.Equals("Debug", StringComparison.OrdinalIgnoreCase);
        public bool HasEvidenceExpression => Value.Contains("$(", StringComparison.Ordinal) || Value.Contains("@(", StringComparison.Ordinal);
        public bool ChangesSourceInclusion() => Name switch
        {
            "DefaultItemExcludes" or "DefaultExcludesInProjectFolder" => true,
            "EnableDefaultCompileItems" or "EnableDefaultItems" => IsDisabled(Value),
            _ => false
        };

        public string? FindSourceProblem() => Name.ToUpperInvariant() switch
        {
            "DEFAULTITEMEXCLUDES" or "DEFAULTEXCLUDESINPROJECTFOLDER" => CustomDefaults,
            "ENABLEDEFAULTCOMPILEITEMS" or "ENABLEDEFAULTITEMS" when !bool.TryParse(Value, out _) => "Cannot statically determine " + Name + ".",
            "CONFIGURATION" when !IsDebug => DebugOnly,
            _ => null
        };
    }
}
