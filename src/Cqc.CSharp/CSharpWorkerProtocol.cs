using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;
using Cqc.Core;

namespace Cqc.CSharp;

/// <summary>Versioned, private protocol shared by the standalone worker and the migration host.</summary>
public static class CSharpWorkerProtocol
{
    public const string HostArgument = "--csharp-worker";
    internal const string ProtocolVersion = "1";
    internal const string Analyze = "analyze";
    internal const string Execute = "execute";
    internal const string Coverage = "coverage";

    internal sealed record Request(string Operation, [property: JsonRequired] string SchemaVersion = ProtocolVersion)
    {
        public ProjectSnapshot? Snapshot { get; init; }
        public string? RunDirectory { get; init; }
        public LanguageBuildResult? Build { get; init; }
        public MethodFact[]? Methods { get; init; }
    }

    internal sealed record Response<T>(string SchemaVersion, T? Result, string? Error = null);

    internal static readonly JsonSerializerOptions Json = new(Wire.Json)
    {
        WriteIndented = false,
        TypeInfoResolver = new DefaultJsonTypeInfoResolver { Modifiers = { IncludePrivateMetadata } }
    };

    public static async Task<int> RunAsync(TextReader input, TextWriter output, CancellationToken token = default)
    {
        Response<object> response;
        try
        {
            var request = JsonSerializer.Deserialize<Request>(await input.ReadToEndAsync(token), Json);
            if (request?.SchemaVersion != ProtocolVersion)
                throw new JsonException($"C# worker schemaVersion must be {ProtocolVersion}.");
            response = new(ProtocolVersion, await DispatchAsync(request, token));
        }
        catch (Exception error) when (error is JsonException or ArgumentException or IOException or InvalidOperationException
            or System.ComponentModel.Win32Exception or System.Xml.XmlException)
        {
            response = new(ProtocolVersion, null, error.Message);
        }
        await output.WriteLineAsync(JsonSerializer.Serialize(response, Json).AsMemory(), token);
        return response.Error is null ? 0 : 1;
    }

    private static async Task<object> DispatchAsync(Request request, CancellationToken token)
    {
        return request switch
        {
            { Operation: Analyze, Snapshot: { } snapshot } => await new CSharpAnalyzer().AnalyzeAsync(snapshot, token),
            { Operation: Execute, Snapshot: { SourceOnly: false } snapshot, RunDirectory: { } directory } =>
                await new CSharpExecution().ExecuteAsync(snapshot, directory, token),
            { Operation: Coverage, Build: { } build, Methods: { } methods } => new CSharpExecution().ReadCoverage(build, methods),
            _ => throw new JsonException("Invalid C# worker operation or arguments.")
        };
    }

    private static void IncludePrivateMetadata(JsonTypeInfo info)
    {
        // These properties are intentionally absent from public reports and other facts protocols.
        if (info.Type == typeof(SyntaxGap))
        {
            AddMetadata(info, nameof(SyntaxGap.DiagnosticCode));
            AddMetadata(info, nameof(SyntaxGap.Message));
        }
        if (info.Type == typeof(Diagnostic)) AddMetadata(info, nameof(Diagnostic.IsAnalyzerFailure));
    }

    private static void AddMetadata(JsonTypeInfo info, string propertyName)
    {
        var source = info.Type.GetProperty(propertyName)!;
        var property = info.CreateJsonPropertyInfo(source.PropertyType, "worker" + propertyName);
        property.Get = source.GetValue;
        property.Set = source.SetValue;
        info.Properties.Add(property);
    }
}
