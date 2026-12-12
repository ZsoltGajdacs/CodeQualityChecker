using Cqc.Core;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Cqc.CSharp;

internal static class TopLevelFacts
{
    public static TypeFact Owner(TopLevelUnit unit, ParsedProject project, bool canMeasure)
    {
        var complete = canMeasure && unit.HasCompleteStatements;
        return new(unit.OwnerId(project), "csharp", unit.Location, false)
        {
            IsTest = project.Options.TestProject, ContextId = project.ContextId, QualifiedName = TopLevelUnit.EntryPoint,
            Complete = false, Evidence = new(complete, true, false, false, false, [])
        };
    }

    public static IEnumerable<ExecutableFact> Collect(TopLevelUnit unit, TypeFact owner, bool isSharedSource)
    {
        if (owner.Evidence?.Syntax == true) yield return EntryPoint(unit, owner.Id, isSharedSource);

        foreach (var local in unit.Statements.SelectMany(statement => statement.DescendantNodes().OfType<LocalFunctionStatementSyntax>()))
        {
            if (MethodDeclarations.Body(local) is not { } body) continue;
            if (!SourceEvidence.NoErrors(local)) continue;
            var identity = ExecutableSyntax.SharedSourceIdentity(local, MethodDeclarations.SourceAnchor(local).SpanStart, isSharedSource);
            yield return new ExecutableRegion("top-level local function", local, [body]).Measure(owner.Id, identity);
        }
    }

    private static ExecutableFact EntryPoint(TopLevelUnit unit, string ownerId, bool isSharedSource)
    {
        var bodies = unit.Statements.Select(statement => statement.Statement).Where(statement => statement is not LocalFunctionStatementSyntax).ToArray();
        var entry = new ExecutableRegion("top-level statements", unit.Statements[0], bodies)
        {
            End = unit.Statements[^1].Span.End, CompareForDuplication = false
        };
        return entry.Measure(ownerId, isSharedSource ? $"{unit.Tree.FilePath}:{TopLevelUnit.EntryPoint}" : null);
    }
}
