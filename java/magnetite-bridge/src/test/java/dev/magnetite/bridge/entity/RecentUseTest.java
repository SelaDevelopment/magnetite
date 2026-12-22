package dev.magnetite.bridge.entity;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import org.junit.jupiter.api.Test;

/** Tests how long values are held after a use. */
final class RecentUseTest {

    private static final int SPAN = 5;

    private static void pass(RecentUse<Integer, String> held, int ticks) {
        for (int i = 0; i < ticks; i++) {
            held.tick();
        }
    }

    @Test
    void valuesStayForASpanAndThenGo() {
        RecentUse<Integer, String> held = new RecentUse<>(SPAN);
        held.use(1, "first");
        pass(held, SPAN);
        assertTrue(held.holds("first"));
        pass(held, SPAN);
        assertFalse(held.holds("first"));
    }

    @Test
    void anotherUseHoldsAValueLonger() {
        RecentUse<Integer, String> held = new RecentUse<>(SPAN);
        held.use(1, "first");
        pass(held, SPAN);
        held.use(1, "first");
        pass(held, SPAN);
        assertTrue(held.holds("first"));
    }
}
