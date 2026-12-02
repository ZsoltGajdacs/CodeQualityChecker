package cqc;

import com.github.javaparser.ast.Node;
import com.github.javaparser.resolution.Resolvable;
import com.github.javaparser.resolution.declarations.ResolvedMethodDeclaration;
import java.util.IdentityHashMap;
import java.util.Map;
import java.util.Optional;

/** Shares symbol resolution for each call site within one type analysis. */
final class CallResolution {
    private final Map<Node, Optional<ResolvedMethodDeclaration>> results = new IdentityHashMap<>();

    <T extends Node & Resolvable<ResolvedMethodDeclaration>> Optional<ResolvedMethodDeclaration> resolve(T call) {
        return results.computeIfAbsent(call, ignored -> tryResolve(call));
    }

    private static Optional<ResolvedMethodDeclaration> tryResolve(Resolvable<ResolvedMethodDeclaration> call) {
        try { return Optional.of(call.resolve()); }
        catch (RuntimeException exception) { return Optional.empty(); }
    }
}
