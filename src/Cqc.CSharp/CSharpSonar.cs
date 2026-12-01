using System.Collections.Immutable;
using System.Globalization;
using System.Reflection;
using System.Runtime.Loader;
using Cqc.Core;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Diagnostics;
using Diagnostic = Cqc.Core.Diagnostic;

namespace Cqc.CSharp;

internal static class CSharpSonar
{
    private static readonly string AnalyzerDirectory = Path.Combine(AppContext.BaseDirectory, "sonar-csharp");
    private static readonly SonarLoadContext Loader = new(AnalyzerDirectory);

    public static async Task<SonarScan> AnalyzeAsync(
        ProjectCompilation[] projects, string[] selectedFiles, CancellationToken token)
    {
        var selection = selectedFiles.ToHashSet(StringComparer.Ordinal);
        var violations = new List<SonarViolation>();
        var diagnostics = new List<Diagnostic>();
        ImmutableArray<DiagnosticAnalyzer> analyzers;
        try
        {
            token.ThrowIfCancellationRequested();
            var reference = new AnalyzerFileReference(Path.Combine(AnalyzerDirectory, "SonarAnalyzer.CSharp.dll"), Loader);
            reference.AnalyzerLoadFailed += (_, _) => diagnostics.Add(Unavailable());
            analyzers = reference.GetAnalyzers(LanguageNames.CSharp);
        }
        catch (Exception error) when (IsAnalyzerFailure(error))
        {
            return new([], [Unavailable()]);
        }
        if (analyzers.IsEmpty) return new([], [Unavailable()]);

        foreach (var project in projects.Where(project => project.Source.Trees.Any(tree => selection.Contains(tree.FilePath))))
        {
            token.ThrowIfCancellationRequested();
            var scan = await AnalyzeProjectAsync(project, analyzers, selection, token);
            violations.AddRange(scan.Violations);
            diagnostics.AddRange(scan.Diagnostics);
        }
        return new(violations.ToArray(), diagnostics.Distinct().ToArray());
    }

    private static async Task<SonarScan> AnalyzeProjectAsync(
        ProjectCompilation project, ImmutableArray<DiagnosticAnalyzer> analyzers, HashSet<string> selection, CancellationToken token)
    {
        try
        {
            var compilation = project.Compilation;
            // This Sonar release expects Roslyn's per-tree options provider to be present.
            if (compilation.Options.SyntaxTreeOptionsProvider is null)
                compilation = compilation.WithOptions(compilation.Options.WithSyntaxTreeOptionsProvider(DefaultTreeOptions.Instance));
            var results = await compilation.WithAnalyzers(analyzers).GetAnalyzerDiagnosticsAsync(token);
            var violations = results.Where(issue => !issue.IsSuppressed && issue.Location.SourceTree is { } tree &&
                    selection.Contains(tree.FilePath))
                .Select(ToViolation).ToArray();
            return new(violations, results.Any(issue => issue.Id is "AD0001" or "AD0002") ? [ProjectFailure(project)] : []);
        }
        catch (Exception error) when (IsAnalyzerFailure(error))
        {
            return new([], [ProjectFailure(project)]);
        }
    }

    private static SonarViolation ToViolation(Microsoft.CodeAnalysis.Diagnostic issue)
    {
        var span = issue.Location.GetLineSpan();
        var endsAtStartOfNextLine = span.EndLinePosition.Line > span.StartLinePosition.Line &&
            span.EndLinePosition.Character == 0;
        var location = SourceLocation.Of(issue.Location);
        return new(issue.Id, issue.GetMessage(CultureInfo.InvariantCulture), issue.Severity.ToString().ToLowerInvariant(),
            endsAtStartOfNextLine ? location with { EndLine = location.EndLine - 1 } : location)
        {
            StartColumn = span.StartLinePosition.Character + 1,
            EndColumn = endsAtStartOfNextLine ? null : span.EndLinePosition.Character + 1
        };
    }

    private static Diagnostic ProjectFailure(ProjectCompilation project) =>
        new("sonar.csharp.failed", "One or more Sonar C# analyzers failed for this compilation.",
            project.Source.Path == "." ? null : project.Source.Path, "csharp");

    private static Diagnostic Unavailable() =>
        new("sonar.csharp.unavailable", "Could not load the bundled Sonar C# analyzer.", Language: "csharp");

    private static bool IsAnalyzerFailure(Exception error) =>
        error is IOException or UnauthorizedAccessException or BadImageFormatException or
            ReflectionTypeLoadException or TypeLoadException or TargetInvocationException or InvalidOperationException;

    private sealed class DefaultTreeOptions : SyntaxTreeOptionsProvider
    {
        internal static readonly DefaultTreeOptions Instance = new();

        public override GeneratedKind IsGenerated(SyntaxTree tree, CancellationToken cancellationToken) => GeneratedKind.Unknown;

        public override bool TryGetDiagnosticValue(
            SyntaxTree tree, string diagnosticId, CancellationToken cancellationToken, out ReportDiagnostic severity) =>
            TryGetGlobalDiagnosticValue(diagnosticId, cancellationToken, out severity);

        public override bool TryGetGlobalDiagnosticValue(
            string diagnosticId, CancellationToken cancellationToken, out ReportDiagnostic severity)
        {
            severity = ReportDiagnostic.Default;
            return false;
        }
    }

    private sealed class SonarLoadContext(string directory) : AssemblyLoadContext, IAnalyzerAssemblyLoader
    {
        public Assembly LoadFromPath(string fullPath) => LoadFromAssemblyPath(fullPath);

        public void AddDependencyLocation(string fullPath)
        {
            // Sonar and its private dependencies are staged together in the package directory.
        }

        protected override Assembly? Load(AssemblyName assemblyName)
        {
            var path = Path.Combine(directory, assemblyName.Name + ".dll");
            return File.Exists(path) ? LoadFromAssemblyPath(path) : null;
        }
    }
}
