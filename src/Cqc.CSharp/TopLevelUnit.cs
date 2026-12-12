using Cqc.Core;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Text;

namespace Cqc.CSharp;

internal sealed record TopLevelUnit(SyntaxTree Tree, GlobalStatementSyntax[] Statements)
{
    public const string EntryPoint = "<top-level>";
    public Microsoft.CodeAnalysis.Diagnostic[] ParseErrors { get; init; } = [];

    public string OwnerId(ParsedProject project) => $"{project.Path}#{EntryPoint}@{Tree.FilePath}";
    public Cqc.Core.Location Location => SourceLocation.Of(Tree.GetLocation(TextSpan.FromBounds(Statements[0].SpanStart, Statements[^1].Span.End)));

    public static IReadOnlyDictionary<SyntaxTree, TopLevelUnit> Discover(SyntaxTree[] trees, CancellationToken token)
    {
        var result = new Dictionary<SyntaxTree, TopLevelUnit>();
        foreach (var tree in trees)
        {
            token.ThrowIfCancellationRequested();
            var statements = tree.GetCompilationUnitRoot(token).Members.OfType<GlobalStatementSyntax>().ToArray();
            if (statements.Length != 0)
                result.Add(tree, new(tree, statements) { ParseErrors = SourceEvidence.ParserErrors(tree, token).ToArray() });
        }
        return result;
    }

    public bool Contains(Microsoft.CodeAnalysis.Diagnostic diagnostic) => MisplacedStatement(diagnostic) ||
        Statements.Any(statement => statement.Span.Contains(diagnostic.Location.SourceSpan));

    public bool CanMeasure(ParsedProject project) => project.Options.Complete && StaticProblem(project) is null &&
        !ParseErrors.Any(MisplacedStatement);

    public bool HasCompleteStatements => !ParseErrors.Any(Contains) && Statements.All(SourceEvidence.NoErrors);

    public string? StaticProblem(ParsedProject project)
    {
        if (!project.Options.Complete) return null;
        if (project.Options.ParseOptions.LanguageVersion < LanguageVersion.CSharp9)
            return "Top-level statements require C# 9.0 or later.";
        if (project.Path != "." && project.TopLevel.Count > 1)
            return "CS8802: Only one compilation unit can have top-level statements.";
        return null;
    }

    public SyntaxGap Gap(ParsedProject project, string message, Cqc.Core.Location location) =>
        new(Tree.FilePath, "csharp", project.ContextId, "csharp.parse")
        {
            Message = message, Location = location, Construct = "top-level statement",
            TypeId = OwnerId(project), UnknownEntities = false
        };

    private static bool MisplacedStatement(Microsoft.CodeAnalysis.Diagnostic diagnostic) => diagnostic.Id == "CS8803";
}
