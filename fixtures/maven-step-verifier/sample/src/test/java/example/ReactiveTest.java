package example;

import java.util.function.Predicate;
import org.junit.jupiter.api.Test;
import reactor.core.publisher.Mono;
import reactor.test.StepVerifier;

class ReactiveTest {
    @Test
    void verifiesValueAndCompletion() {
        Mono<String> result = Mono.just(1)
            .flatMap(value -> Mono.fromSupplier(() -> Counter.increment(value)))
            .map(Object::toString);
        StepVerifier.create(result).expectNext("2").verifyComplete();
    }

    @Test
    void verifiesErrorWithPredicate() {
        StepVerifier.create(Mono.error(new IllegalArgumentException("bad value")))
            .verifyErrorMatches(messageIs("bad value"));
    }

    @Test
    void configuresExpectationOnly() {
        StepVerifier.create(Mono.just(1)).expectNext(1).expectComplete();
    }

    @Test
    void startsVerificationWithoutChecking() {
        StepVerifier.create(Mono.empty()).expectComplete().verifyLater();
    }

    @Test
    void invokesUnrelatedMethod() {
        new Counter().verifyComplete();
    }

    private Predicate<Throwable> messageIs(String expected) {
        return error -> expected.equals(error.getMessage());
    }
}
