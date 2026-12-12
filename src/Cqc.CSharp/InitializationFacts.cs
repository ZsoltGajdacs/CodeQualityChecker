using Cqc.Core;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Cqc.CSharp;

internal static class InitializationFacts
{
    public static IEnumerable<ExecutableFact> InType(TypeDeclarationSyntax declaration, string typeId, SourceAnalysisContext context)
    {
        if (PrimaryConstructor(declaration, context.Options.ParseOptions) is { } region)
            yield return Create(region, typeId, context);

        foreach (var member in declaration.Members)
        foreach (var (kind, initializer) in Initializers(member))
        {
            if (SourceEvidence.NoErrors(initializer))
                yield return Create(new(kind, initializer, [initializer.Value]), typeId, context);
        }
    }

    private static ExecutableRegion? PrimaryConstructor(TypeDeclarationSyntax declaration, CSharpParseOptions options)
    {
        if (declaration.ParameterList is not { } parameters) return null;
        if (!SourceEvidence.NoErrors(parameters)) return null;
        if (SourceEvidence.UnavailablePrimaryConstructor(declaration, options) is not null) return null;

        var arguments = declaration.BaseList?.Types.OfType<PrimaryConstructorBaseTypeSyntax>().FirstOrDefault()?.ArgumentList;
        if (arguments is not null && !SourceEvidence.NoErrors(arguments)) return null;

        var expressions = arguments?.Arguments.Select(argument => argument.Expression).ToArray() ?? [];
        return new("primary constructor", parameters, expressions) { End = arguments?.Span.End ?? parameters.Span.End };
    }

    private static IEnumerable<(string Kind, EqualsValueClauseSyntax Initializer)> Initializers(MemberDeclarationSyntax member) => member switch
    {
        FieldDeclarationSyntax field when !field.Modifiers.Any(SyntaxKind.ConstKeyword) => FieldInitializers("field initializer", field.Declaration),
        EventFieldDeclarationSyntax field => FieldInitializers("event initializer", field.Declaration),
        PropertyDeclarationSyntax { Initializer: { } initializer } => [("property initializer", initializer)],
        _ => []
    };

    private static IEnumerable<(string, EqualsValueClauseSyntax)> FieldInitializers(string kind, VariableDeclarationSyntax declaration) =>
        declaration.Variables.Select(variable => variable.Initializer).OfType<EqualsValueClauseSyntax>().Select(initializer => (kind, initializer));

    private static ExecutableFact Create(ExecutableRegion region, string typeId, SourceAnalysisContext context) =>
        region.Measure(typeId, ExecutableSyntax.SharedSourceIdentity(region.Anchor, region.Anchor.SpanStart, context.IsSharedSource));
}
