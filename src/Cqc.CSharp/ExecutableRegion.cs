using Cqc.Core;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Text;

namespace Cqc.CSharp;

internal sealed record ExecutableRegion(string Kind, SyntaxNode Anchor, SyntaxNode[] Bodies)
{
    public int End { get; init; } = Anchor.Span.End;
    public bool CompareForDuplication { get; init; } = true;

    public ExecutableFact Measure(string ownerId, string? sourceIdentity)
    {
        var nodes = Bodies.SelectMany(ExecutableSyntax.Nodes).ToArray();
        var tree = Anchor.SyntaxTree;
        var location = tree.GetLocation(TextSpan.FromBounds(Anchor.SpanStart, End));
        return new()
        {
            Id = FormattableString.Invariant($"{ownerId}#{Kind}@{tree.FilePath}:{Anchor.SpanStart}"),
            TypeId = ownerId, Language = "csharp", Kind = Kind, Location = SourceLocation.Of(location),
            Complexity = ExecutableSyntax.Complexity(nodes), NodeCount = nodes.Length,
            Fingerprints = CompareForDuplication ? StructuralFingerprint.Create(nodes) : [],
            DuplicationLines = CompareForDuplication ? DuplicationLineCount.Measure(tree, Bodies) : null,
            SourceIdentity = sourceIdentity
        };
    }
}
