using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Cqc.CSharp;

/// <summary>Syntax measurements remain available when target symbols cannot be resolved.</summary>
internal sealed record MethodMeasurement
{
    public int Complexity { get; init; }
    public int Lines { get; init; }
    public int NodeCount { get; init; }

    public static MethodMeasurement Read(SyntaxNode[] nodes)
    {
        var lines = nodes.OfType<StatementSyntax>().Where(x => x is not BlockSyntax and not LocalFunctionStatementSyntax)
            .SelectMany(x => x.DescendantTokens().Where(t => !t.IsKind(SyntaxKind.OpenBraceToken) && !t.IsKind(SyntaxKind.CloseBraceToken))
                .Select(t => t.GetLocation().GetLineSpan().StartLinePosition.Line)).Distinct().Count();
        if (lines == 0 && nodes.OfType<ArrowExpressionClauseSyntax>().Any()) lines = 1;
        return new() { Complexity = ExecutableSyntax.Complexity(nodes), Lines = lines, NodeCount = nodes.Length };
    }
}
