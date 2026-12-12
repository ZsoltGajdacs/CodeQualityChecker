namespace Cqc.Core;

internal static class DuplicationRules
{
    public static FamilyResult Evaluate(RuleContext context, QualityConfig config)
    {
        var minLines = Math.Max(QualityConfig.MinimumDuplicateLines, config.DuplicateMinLines);
        var eligible = context.Index.Executables.Where(executable => Eligible(executable, minLines, config.DuplicateMinNodes))
            .DistinctBy(executable => executable.Id, StringComparer.Ordinal).ToArray();
        var groups = DuplicateGroups.Find(eligible, config.DuplicateSimilarity, context.CancellationToken).ToArray();
        var findings = groups.Select(group => group.Finding).ToArray();
        var origins = groups.ToDictionary(group => group.Finding.Id, group => group.Origins, StringComparer.Ordinal);
        var incompleteTypes = context.Facts.Types.Where(type => context.Structure.IncompleteLanguages.Contains(type.Language))
            .Select(type => type.Id).ToHashSet(StringComparer.Ordinal);
        return context.Finish(new()
        {
            Family = "duplication",
            Types = context.Facts.Types,
            Findings = findings,
            Incomplete = context.Structure.HasIncompleteSelectedLanguage,
            Contributions = Contributions(context.Index.Executables, eligible),
            IncludeTouchedDeclaration = (type, scope) => scope.IsWholeFile(type.Location.File),
            Aggregate = evidence => evidence.Assess(
                declarationBlockers: incompleteTypes.Contains(evidence.TypeId) ? ["structure.incomplete"] : [])
                with { Metrics = Metrics(evidence.Contributions, evidence.Findings.Count()) },
            FindingOrigins = id => origins[id]
        });
    }

    private static IEnumerable<ScoringContribution> Contributions(StructuralExecutable[] executables, StructuralExecutable[] eligible)
    {
        var candidates = eligible.ToHashSet();
        foreach (var executable in executables)
            yield return new(executable.TypeId, executable.Location)
            {
                DuplicateCandidate = candidates.Remove(executable)
                    ? executable.IsMethod ? DuplicateCandidateKind.Method : DuplicateCandidateKind.Executable : null
            };
    }

    private static SortedDictionary<string, double?> Metrics(ScoringContribution[] entries, int groups) =>
        new(StringComparer.Ordinal)
        {
            ["eligibleMethods"] = entries.Count(entry => entry.DuplicateCandidate == DuplicateCandidateKind.Method),
            ["eligibleExecutables"] = entries.Count(entry => entry.DuplicateCandidate is not null),
            ["duplicateGroups"] = groups
        };

    private static bool Eligible(StructuralExecutable executable, int minLines, int minNodes)
        => executable.Syntax && executable.DuplicationLines >= minLines
            && executable.NodeCount >= minNodes && executable.Fingerprints.Length > 0;

}
