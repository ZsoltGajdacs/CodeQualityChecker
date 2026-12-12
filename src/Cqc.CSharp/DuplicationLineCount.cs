using Microsoft.CodeAnalysis;

namespace Cqc.CSharp;

internal static class DuplicationLineCount
{
    public static int Measure(SyntaxNode? body) => body is null ? 0 : Measure(body.SyntaxTree, [body]);

    public static int Measure(SyntaxTree tree, IEnumerable<SyntaxNode> bodies)
    {
        var sourceLines = tree.GetText().Lines;
        var codeLines = new HashSet<int>();
        foreach (var token in bodies.SelectMany(ExecutableSyntax.CodeTokens))
        {
            int line = sourceLines.GetLineFromPosition(token.SpanStart).LineNumber;
            foreach (var part in token.Text.AsSpan().EnumerateLines())
            {
                if (!part.IsWhiteSpace()) codeLines.Add(line);
                line++;
            }
        }
        return codeLines.Count;
    }
}
