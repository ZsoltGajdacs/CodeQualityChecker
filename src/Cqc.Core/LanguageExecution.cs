namespace Cqc.Core;

public sealed record LanguageBuildResult(string Language, string[] Reports, SortedDictionary<string, string> ToolVersions)
{
    public SortedDictionary<string, string> ReportModules { get; init; } = new(StringComparer.Ordinal);
    public string? SourceRoot { get; init; }
    public IReadOnlyDictionary<string, string> ProjectOutputs { get; init; } = new Dictionary<string, string>(StringComparer.Ordinal);
    public Diagnostic[] Diagnostics { get; init; } = [];
    public string? ReferenceManifestName { get; init; }
}

/// <summary>Optional build/report integration supplied by each language module.</summary>
public interface ILanguageExecution
{
    string Language { get; }
    string? CoverageIdentityVersion => null;
    Task<LanguageBuildResult> ExecuteAsync(ProjectSnapshot snapshot, string runDirectory, CancellationToken cancellationToken);
    MethodCoverage[] ReadCoverage(LanguageBuildResult build, IEnumerable<MethodFact> methods);
    MethodCoverage[] ReadCoverage(LanguageBuildResult build, IEnumerable<MethodFact> methods, ICollection<Diagnostic> diagnostics) =>
        ReadCoverage(build, methods);

    Task<MethodCoverage[]> ReadCoverageAsync(LanguageBuildResult build, IEnumerable<MethodFact> methods,
        ICollection<Diagnostic> diagnostics, CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        return Task.FromResult(ReadCoverage(build, methods, diagnostics));
    }
}
