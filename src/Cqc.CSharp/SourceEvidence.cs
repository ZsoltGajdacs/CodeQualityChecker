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

    internal static IEnumerable<Microsoft.CodeAnalysis.Diagnostic> ParserErrors(SyntaxTree tree, CancellationToken token) =>
        tree.GetDiagnostics(token).Where(item => item.Severity == DiagnosticSeverity.Error);

    internal static IEnumerable<SyntaxGap> Gaps(ProjectCompilation project, CancellationToken token)
    {
        return project.Source.Trees.SelectMany(tree => Gaps(tree, project, token));
    }

    private static IEnumerable<SyntaxGap> Gaps(SyntaxTree tree, ProjectCompilation compilation, CancellationToken token)
    {
        var project = compilation.Source;
        var unit = project.TopLevel.GetValueOrDefault(tree);
        foreach (var diagnostic in project.Options.Diagnostics)
            yield return new(tree.FilePath, diagnostic.Language ?? "csharp", project.ContextId, diagnostic.Code) { Message = diagnostic.Message };
        foreach (var diagnostic in unit?.ParseErrors ?? ParserErrors(tree, token))
            yield return ParseGap(diagnostic, project, compilation.SourceOnly ? unit : null);
        foreach (var gap in PrimaryConstructorGaps(tree, project, token))
            yield return gap;
        foreach (var gap in TopLevelGaps(unit, compilation))
            yield return gap;
    }

    private static SyntaxGap ParseGap(Microsoft.CodeAnalysis.Diagnostic diagnostic, ParsedProject project, TopLevelUnit? unit)
    {
        var location = SourceLocation.Of(diagnostic.Location);
        var message = $"{diagnostic.Id}: {diagnostic.GetMessage(System.Globalization.CultureInfo.InvariantCulture)}";
        if (unit?.Contains(diagnostic) == true) return unit.Gap(project, message, location);
        return new(location.File, "csharp", project.ContextId, "csharp.parse") { Message = message, Location = location };
    }

    private static IEnumerable<SyntaxGap> PrimaryConstructorGaps(SyntaxTree tree, ParsedProject project, CancellationToken token)
    {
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
    }

    private static IEnumerable<SyntaxGap> TopLevelGaps(TopLevelUnit? unit, ProjectCompilation compilation)
    {
        if (unit is null) yield break;
        var project = compilation.Source;
        if (compilation.SourceOnly)
        {
            if (unit.StaticProblem(project) is { } problem) yield return unit.Gap(project, problem, unit.Location);
            yield break;
        }

        foreach (var statement in unit.Statements)
            yield return new(unit.Tree.FilePath, "csharp", project.ContextId, "csharp.unmodeled_executable")
            {
                Location = SourceLocation.Of(statement), Construct = "top-level statement",
                Message = "CQC cannot measure the top-level statement."
            };
    }
}
