using Cqc.Core;
using Cqc.Server.Reporting;
using Cqc.CSharp;
using Cqc.Java;
using Cqc.TypeScript;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Hosting;
using Microsoft.Extensions.Logging;

if (args is [CSharpWorkerProtocol.HostArgument])
    return await CSharpWorkerProtocol.RunAsync(Console.In, Console.Out);

var builder = Host.CreateApplicationBuilder(args);
builder.Logging.ClearProviders();
builder.Logging.AddConsole(options => options.LogToStandardErrorThreshold = LogLevel.Trace);
builder.Services.AddSingleton<ILanguageAnalyzer>(_ => CSharpProcessAnalyzer.ForCurrentHost());
builder.Services.AddSingleton<ILanguageAnalyzer, JavaAnalyzer>();
builder.Services.AddSingleton<ILanguageAnalyzer, TypeScriptAnalyzer>();
builder.Services.AddSingleton<AnalysisService>();
builder.Services.AddSingleton(TimeProvider.System);
builder.Services.AddSingleton<ReportStore>();
builder.Services.AddMcpServer().WithStdioServerTransport().WithTools<QualityTools>();
await builder.Build().RunAsync();
return 0;
