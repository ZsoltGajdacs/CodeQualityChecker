using Cqc.Core;

namespace Cqc.CSharp;

/// <summary>Nearest containing project, preserving the first module when directories tie.</summary>
internal sealed class ProjectOwnership
{
    private readonly Dictionary<string, ProjectModule[]> projects = new(StringComparer.Ordinal);

    internal ProjectOwnership(IEnumerable<ProjectModule> modules)
    {
        var candidates = modules.Where(module => module.Language == "csharp"
            && module.Path.EndsWith(".csproj", StringComparison.OrdinalIgnoreCase));
        foreach (var group in candidates.GroupBy(module => Directory(module.Path), StringComparer.Ordinal))
            projects.Add(group.Key, group.ToArray());
    }

    internal ProjectModule? ForFile(string file) => Candidates(file).FirstOrDefault();

    internal IReadOnlyList<ProjectModule> Candidates(string file)
    {
        for (var directory = Directory(file); ; directory = Directory(directory))
        {
            if (projects.TryGetValue(directory, out var candidates)) return candidates;
            if (directory.Length == 0) return [];
        }
    }

    internal bool IsAmbiguous(ProjectModule? project) => project is not null && Candidates(project.Path).Count > 1;
    private static string Directory(string path) => Path.GetDirectoryName(path)?.Replace('\\', '/') ?? "";
}
