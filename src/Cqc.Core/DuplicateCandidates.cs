namespace Cqc.Core;

internal sealed record DuplicateMatch(StructuralExecutable Left, StructuralExecutable Right, double Similarity);

/// <summary>Exact Jaccard search. Postings exclude disjoint pairs; dense postings use direct comparison.</summary>
internal sealed class DuplicateCandidates(StructuralExecutable[] executables, CancellationToken token)
{
    private readonly record struct Candidate(StructuralExecutable Body, HashSet<string> Fingerprints);

    internal long Comparisons { get; private set; }

    internal IEnumerable<DuplicateMatch> Matches(double threshold) => executables
        .GroupBy(executable => executable.Language, StringComparer.Ordinal).SelectMany(group => MatchesGroup(group.ToArray(), threshold));

    private IEnumerable<DuplicateMatch> MatchesGroup(StructuralExecutable[] members, double threshold)
    {
        token.ThrowIfCancellationRequested();
        var candidates = members.Select(executable => new Candidate(executable, executable.Fingerprints.ToHashSet(StringComparer.Ordinal))).ToArray();
        var postings = candidates.SelectMany((candidate, index) => candidate.Fingerprints.Select(fingerprint => (fingerprint, index)))
            .ToLookup(entry => entry.fingerprint, entry => entry.index, StringComparer.Ordinal);
        for (var left = 0; left < members.Length; left++)
        {
            token.ThrowIfCancellationRequested();
            foreach (var right in Candidates(left, candidates, postings, threshold))
            {
                token.ThrowIfCancellationRequested();
                if (Match(candidates[left], candidates[right], threshold) is { } match)
                    yield return match;
            }
        }
    }

    private DuplicateMatch? Match(Candidate left, Candidate right, double threshold)
    {
        if (left.Body.SourceIdentity is { } source && source == right.Body.SourceIdentity) return null;
        if (SizeBound(left.Fingerprints, right.Fingerprints) < threshold) return null;
        Comparisons++;
        var shared = left.Fingerprints.Count(right.Fingerprints.Contains);
        var total = left.Fingerprints.Count + right.Fingerprints.Count - shared;
        var similarity = total == 0 ? 0 : (double)shared / total;
        return similarity >= threshold ? new(left.Body, right.Body, similarity) : null;
    }

    private IEnumerable<int> Candidates(int left, Candidate[] members, ILookup<string, int> postings, double threshold)
    {
        var remaining = members.Length - left - 1;
        var fingerprints = members[left].Fingerprints;
        if (threshold == 0 || HasDensePostings(remaining, fingerprints, postings))
            return Enumerable.Range(left + 1, remaining);
        var candidates = new HashSet<int>();
        foreach (var fingerprint in fingerprints)
            foreach (var right in postings[fingerprint])
            {
                token.ThrowIfCancellationRequested();
                if (right > left) candidates.Add(right);
            }
        return candidates.Order();
    }

    // Repeatedly merging ubiquitous postings costs more than checking a dense set directly.
    private static bool HasDensePostings(int remaining, HashSet<string> fingerprints, ILookup<string, int> postings) =>
        remaining >= 32 && fingerprints.Sum(fingerprint => (long)postings[fingerprint].Count()) >= 2L * remaining;

    private static double SizeBound(HashSet<string> left, HashSet<string> right) =>
        (double)Math.Min(left.Count, right.Count) / Math.Max(left.Count, right.Count);

    // Used by the performance harness to measure actual exact comparisons outside timed runs.
    internal static long CountComparisons(MethodFact[] methods, double threshold, CancellationToken token)
    {
        var search = new DuplicateCandidates(methods.Select(StructuralExecutable.FromMethod).ToArray(), token);
        foreach (var match in search.Matches(threshold)) { }
        return search.Comparisons;
    }
}
