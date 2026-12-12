using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Cqc.CSharp;

internal static class ExecutableSyntax
{
    public static IEnumerable<SyntaxNode> Nodes(SyntaxNode root) => root.DescendantNodesAndSelf(descendIntoChildren: node =>
        ReferenceEquals(node, root) || OwnsChildren(node));

    public static IEnumerable<SyntaxToken> CodeTokens(SyntaxNode body) =>
        body.DescendantTokens(descendIntoChildren: OwnsChildren)
            .Where(token => !token.IsMissing && token.Kind() is not (SyntaxKind.OpenBraceToken or SyntaxKind.CloseBraceToken));

    public static int Complexity(IEnumerable<SyntaxNode> nodes) => 1 + nodes.Count(IsDecision);

    public static string? SharedSourceIdentity(SyntaxNode anchor, int position, bool isSharedSource) => isSharedSource
        ? FormattableString.Invariant($"{anchor.SyntaxTree.FilePath}:{position}:{anchor.RawKind}")
        : null;

    private static bool OwnsChildren(SyntaxNode node) => node is not (LocalFunctionStatementSyntax or BaseTypeDeclarationSyntax);

    private static bool IsDecision(SyntaxNode node) => node is IfStatementSyntax or ForStatementSyntax or ForEachStatementSyntax or
        ForEachVariableStatementSyntax or WhileStatementSyntax or DoStatementSyntax or CatchClauseSyntax or ConditionalExpressionSyntax or
        CaseSwitchLabelSyntax or CasePatternSwitchLabelSyntax or SwitchExpressionArmSyntax ||
        node is BinaryExpressionSyntax binary && binary.Kind() is SyntaxKind.LogicalAndExpression or SyntaxKind.LogicalOrExpression or SyntaxKind.CoalesceExpression ||
        node is ConditionalAccessExpressionSyntax;
}
