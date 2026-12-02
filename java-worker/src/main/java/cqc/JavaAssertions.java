package cqc;

import com.github.javaparser.resolution.declarations.ResolvedMethodDeclaration;
import java.util.Map;
import java.util.Set;

/** Classifies resolved calls that perform an observable test verification. */
final class JavaAssertions {
    private static final Set<String> ASSERTJ = Set.of("is", "has", "contains", "doesNot", "startsWith",
        "endsWith", "satisfies", "matches", "allMatch", "anyMatch", "noneMatch", "allSatisfy",
        "anySatisfy", "assertThatThrownBy");
    private static final Map<String, Set<String>> REACTOR = Map.of(
        "reactor.test.StepVerifier", Set.of("verify", "verifyThenAssertThat"),
        "reactor.test.StepVerifier.LastStep", Set.of("verifyComplete", "verifyError", "verifyErrorMessage",
            "verifyErrorMatches", "verifyErrorSatisfies", "verifyTimeout")
    );

    static boolean recognizes(ResolvedMethodDeclaration method) {
        String owner = method.declaringType().getQualifiedName();
        String name = method.getName();
        if (owner.startsWith("org.junit.")) return junitAssertion(name);
        if (owner.startsWith("org.assertj.")) return ASSERTJ.stream().anyMatch(name::startsWith);
        if (owner.startsWith("org.hamcrest.")) return name.equals("assertThat");
        if (owner.startsWith("org.mockito.")) return mockAssertion(name);
        return REACTOR.getOrDefault(owner, Set.of()).contains(name);
    }

    private static boolean junitAssertion(String name) { return name.startsWith("assert") || name.equals("fail"); }
    private static boolean mockAssertion(String name) { return name.equals("verify") || name.startsWith("verifyNo"); }

    private JavaAssertions() { }
}
