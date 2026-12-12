using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Text;

namespace Cqc.CSharp;

internal sealed class SourceTrees(string root, IReadOnlySet<string> sharedFiles, CancellationToken token)
{
    private sealed record Source(SourceText Text, Dictionary<CSharpParseOptions, SyntaxTree> Variants);

    private readonly Dictionary<string, Source> shared = new(StringComparer.Ordinal);

    public async Task<SyntaxTree[]> ReadAsync(IEnumerable<string> files, CSharpParseOptions options)
    {
        var trees = new List<SyntaxTree>();
        foreach (var file in files)
            trees.Add(await ReadTreeAsync(file, options));
        return trees.ToArray();
    }

    private async Task<SyntaxTree> ReadTreeAsync(string file, CSharpParseOptions options)
    {
        token.ThrowIfCancellationRequested();
        if (!sharedFiles.Contains(file)) return Parse(await ReadTextAsync(file), file, options);

        if (!shared.TryGetValue(file, out var source))
        {
            source = new(await ReadTextAsync(file), []);
            shared.Add(file, source);
        }
        if (!source.Variants.TryGetValue(options, out var tree))
        {
            tree = Parse(source.Text, file, options);
            source.Variants.Add(options, tree);
        }
        return tree;
    }

    private async Task<SourceText> ReadTextAsync(string file) => SourceText.From(await File.ReadAllTextAsync(Path.Combine(root, file), token));

    private SyntaxTree Parse(SourceText text, string file, CSharpParseOptions options) =>
        CSharpSyntaxTree.ParseText(text, options, file, cancellationToken: token);
}
