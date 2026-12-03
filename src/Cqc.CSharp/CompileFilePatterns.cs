using System.Text.RegularExpressions;

namespace Cqc.CSharp;

/// <summary>Matches project-relative item paths against the repository snapshot.</summary>
internal sealed class CompileFilePatterns(string root, string directory, string[] files)
{
    public CompileMatches Match(StaticCompileItem item)
    {
        var patterns = Read(item.Paths.Pattern);
        var excluded = Read(item.Paths.Exclude);
        var matches = files.Where(file => patterns.Contains(file) && !excluded.Contains(file)).ToArray();
        return new(matches, !patterns.Complete || !excluded.Complete || patterns.Patterns.Length == 0,
            excluded.Complete ? item.Condition : null);
    }

    private CompilePatternsResult Read(string value)
    {
        var result = new List<Regex>();
        var complete = true;
        foreach (var item in value.Split(';', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            var pattern = CompilePattern(item);
            if (pattern is null) complete = false;
            else result.Add(pattern);
        }
        return new(result.ToArray(), complete);
    }

    private Regex? CompilePattern(string item)
    {
        var pattern = item.Replace('\\', '/');
        if (!SupportedPattern(pattern)) return null;
        try
        {
            var path = Path.GetRelativePath(root, Path.GetFullPath(pattern, directory)).Replace('\\', '/');
            if (path == ".." || path.StartsWith("../", StringComparison.Ordinal)) return null;
            var regex = Regex.Escape(path).Replace(@"\*\*/", "(?:[^/]+/)*")
                .Replace(@"\*\*", ".*").Replace(@"\*", "[^/]*").Replace(@"\?", "[^/]");
            return new("\\A" + regex + "\\z", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking);
        }
        catch (Exception error) when (error is ArgumentException or NotSupportedException or PathTooLongException)
        {
            return null;
        }
    }

    private static bool SupportedPattern(string pattern)
    {
        if (Path.IsPathRooted(pattern) || pattern.IndexOfAny(['$', '@', '%', ':', '\0']) >= 0) return false;
        if (pattern.Split('/').Any(part => part != "**" && part.Contains("**", StringComparison.Ordinal))) return false;
        var wildcard = pattern.IndexOfAny(['*', '?']);
        return wildcard < 0 || !pattern[wildcard..].Split('/').Contains("..", StringComparer.Ordinal);
    }

    private sealed record CompilePatternsResult(Regex[] Patterns, bool Complete)
    {
        public bool Contains(string file) => Patterns.Any(pattern => pattern.IsMatch(file));
    }
}

internal sealed record CompileMatches(string[] Paths, bool UnsupportedPath, bool? Condition);
