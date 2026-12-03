using System.Text.Json.Serialization;
using Cqc.Core;

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed record QualityReviewRequest
{
    public required string ProjectRoot { get; init; }
    public string? ConfigPath { get; init; }
    public int TimeoutSeconds { get; init; } = 300;

    internal AnalysisRequest ToAnalysisRequest(string scope, bool execute) => new()
    {
        ProjectRoot = ProjectRoot, Scope = scope, Execute = execute, ConfigPath = ConfigPath, TimeoutSeconds = TimeoutSeconds
    };
}
