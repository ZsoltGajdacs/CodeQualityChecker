namespace Cqc.Core;

public sealed record SonarViolation(string Rule, string Message, string Severity, Location Location)
{
    public int? StartColumn { get; init; }
    public int? EndColumn { get; init; }
}

public sealed record SonarScan(SonarViolation[] Violations, Diagnostic[] Diagnostics)
{
    internal static SonarScan? Merge(SonarScan[] scans) => scans.Length == 0 ? null : new(
        scans.SelectMany(scan => scan.Violations).ToArray(),
        scans.SelectMany(scan => scan.Diagnostics).Distinct().ToArray());
}

internal static class SonarFindings
{
    internal static FamilyResult For(SonarScan scan, ProjectSnapshot snapshot, ChangedCodeScope? changed)
    {
        var selected = snapshot.SelectedFiles.ToHashSet(StringComparer.Ordinal);
        return new("sonar", scan.Diagnostics.Length == 0 ? "complete" : "incomplete")
        {
            Diagnostics = scan.Diagnostics,
            Findings = scan.Violations
                .Where(violation => selected.Contains(violation.Location.File) && (changed?.Includes(violation.Location) ?? true))
                .Distinct()
                .OrderBy(violation => violation.Location.File, StringComparer.Ordinal)
                .ThenBy(violation => violation.Location.StartLine)
                .ThenBy(violation => violation.StartColumn)
                .ThenBy(violation => violation.Location.EndLine)
                .ThenBy(violation => violation.EndColumn)
                .ThenBy(violation => violation.Rule, StringComparer.Ordinal)
                .ThenBy(violation => violation.Message, StringComparer.Ordinal)
                .ThenBy(violation => violation.Severity, StringComparer.Ordinal)
                .Select(ToFinding).ToArray()
        };
    }

    private static Finding ToFinding(SonarViolation violation) =>
        new("sonar:" + Wire.Hash(System.Text.Json.JsonSerializer.Serialize(violation, Wire.Json)),
            violation.Rule, violation.Message, "", [], [violation.Location], Deduction: 0)
        {
            Severity = violation.Severity,
            StartColumn = violation.StartColumn,
            EndColumn = violation.EndColumn
        };
}
