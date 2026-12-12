using Cqc.Core;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Cqc.CSharp;

/// <summary>Tracks syntax separately from each project's semantic context.</summary>
internal static class SourceEvidence
{
    internal static bool HasCompleteSyntax(BaseTypeDeclarationSyntax declaration, SourceAnalysisContext context) =>
        context.Options.Complete && NoErrors(declaration) &&
        (declaration is not TypeDeclarationSyntax type || UnavailablePrimaryConstructor(type, context.Options.ParseOptions) is null);

    internal static bool NoErrors(SyntaxNode node) => !node.GetDiagnostics().Any(item => item.Severity == DiagnosticSeverity.Error);

    internal static LanguageVersion? UnavailablePrimaryConstructor(TypeDeclarationSyntax declaration, CSharpParseOptions options)
    {
        if (declaration.ParameterList is null) return null;
        var minimum = declaration switch
        {
            RecordDeclarationSyntax { ClassOrStructKeyword.RawKind: not (int)SyntaxKind.None } => LanguageVersion.CSharp10,
            RecordDeclarationSyntax => LanguageVersion.CSharp9,
            _ => LanguageVersion.CSharp12
        };
        return options.LanguageVersion < minimum ? minimum : null;
    }

    internal static EvidenceState Type(BaseTypeDeclarationSyntax declaration, SourceAnalysisContext context, bool syntaxComplete)
    {
        var semantic = !context.SourceOnly && !context.Model.GetDiagnostics(declaration.Span, context.Token).Any(x => x.Severity == DiagnosticSeverity.Error);
        return new(syntaxComplete, true, semantic, semantic, context.VerifiedContext, []);
    }

    internal static IEnumerable<SyntaxGap> Gaps(ParsedProject project, CancellationToken token)
    {
        return project.Trees.SelectMany(tree => Gaps(tree, project, token));
    }

    private static IEnumerable<SyntaxGap> Gaps(SyntaxTree tree, ParsedProject project, CancellationToken token)
    {
        foreach (var diagnostic in project.Options.Diagnostics)
            yield return new(tree.FilePath, diagnostic.Language ?? "csharp", project.ContextId, diagnostic.Code) { Message = diagnostic.Message };
        foreach (var diagnostic in tree.GetDiagnostics(token).Where(item => item.Severity == DiagnosticSeverity.Error))
            yield return new(tree.FilePath, "csharp", project.ContextId, "csharp.parse")
            { Message = $"{diagnostic.Id}: {diagnostic.GetMessage(System.Globalization.CultureInfo.InvariantCulture)}", Location = SourceLocation.Of(diagnostic.Location) };
        var root = tree.GetRoot(token);
        foreach (var declaration in root.DescendantNodes().OfType<TypeDeclarationSyntax>())
        {
            if (declaration.ParameterList is { } parameters && UnavailablePrimaryConstructor(declaration, project.Options.ParseOptions) is { } minimum)
                yield return new(tree.FilePath, "csharp", project.ContextId, "csharp.parse")
                {
                    Location = SourceLocation.Of(parameters), Construct = "primary constructor",
                    Message = "The primary constructor requires C# " + minimum.ToDisplayString() + "."
                };
        }
        foreach (var statement in root.ChildNodes().OfType<GlobalStatementSyntax>())
            yield return new(tree.FilePath, "csharp", project.ContextId, "csharp.unmodeled_executable")
            {
                Location = SourceLocation.Of(statement), Construct = "top-level statement",
                Message = "CQC cannot measure the top-level statement."
            };
    }
}
