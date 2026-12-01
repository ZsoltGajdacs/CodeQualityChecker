using System.Reflection;
using System.Text.Json;
using Cqc.Core;
using static Cqc.CSharp.CSharpWorkerProtocol;

namespace Cqc.CSharp;

/// <summary>Runs language-specific analysis and build work outside the MCP process.</summary>
public sealed class CSharpProcessAnalyzer(ProcessCommand command) : ILanguageAnalyzer, ILanguageExecution, ILanguageDiscovery
{
    public string Language => "csharp";
    public string? CoverageIdentityVersion => CSharpExecution.MethodIdentityVersion;
    public LanguageDefinition Definition => CSharpDiscovery.Definition;

    public static CSharpProcessAnalyzer ForCurrentHost()
    {
        var executable = Environment.ProcessPath ?? throw new InvalidOperationException("Unable to locate the CQC process.");
        var arguments = Path.GetFileNameWithoutExtension(executable).Equals("dotnet", StringComparison.OrdinalIgnoreCase)
            ? new[] { Assembly.GetEntryAssembly()!.Location, HostArgument }
            : [HostArgument];
        return new(new() { Executable = executable, Arguments = arguments, Directory = AppContext.BaseDirectory });
    }

    public Task<AnalysisFacts> AnalyzeAsync(ProjectSnapshot snapshot, CancellationToken cancellationToken) =>
        CallAsync<AnalysisFacts>(new(Analyze) { Snapshot = snapshot }, cancellationToken);

    public Task<LanguageBuildResult> ExecuteAsync(ProjectSnapshot snapshot, string runDirectory, CancellationToken cancellationToken) =>
        CallAsync<LanguageBuildResult>(new(Execute) { Snapshot = snapshot, RunDirectory = runDirectory }, cancellationToken);

    public MethodCoverage[] ReadCoverage(LanguageBuildResult build, IEnumerable<MethodFact> methods) =>
        new CSharpExecution().ReadCoverage(build, methods);

    public Task<MethodCoverage[]> ReadCoverageAsync(LanguageBuildResult build, IEnumerable<MethodFact> methods,
        ICollection<Diagnostic> diagnostics, CancellationToken cancellationToken) =>
        CallAsync<MethodCoverage[]>(new(Coverage) { Build = build, Methods = methods.ToArray() }, cancellationToken);

    private async Task<T> CallAsync<T>(Request request, CancellationToken token) where T : class
    {
        var payload = JsonSerializer.Serialize(request, Json);
        var run = await ProcessRunner.RunAsync(command with { Input = payload }, token);
        if (run.Output.Length == 0)
            throw new IOException($"C# worker returned no response (exit {run.ExitCode}): {run.Error.Trim()}");
        var response = JsonSerializer.Deserialize<Response<T>>(run.Output, Json);
        if (response?.SchemaVersion != ProtocolVersion)
            throw new JsonException($"C# worker response schemaVersion must be {ProtocolVersion}.");
        if (response.Error is { } error)
        {
            if (request.Operation == Coverage) throw new JsonException(error);
            throw new InvalidOperationException(error);
        }
        if (run.ExitCode != 0 || response.Result is null)
            throw new JsonException($"C# worker returned an invalid response (exit {run.ExitCode}).");
        return response.Result;
    }
}
