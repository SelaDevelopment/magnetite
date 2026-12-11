package dev.magnetite.bridge.server;

import static org.junit.jupiter.api.Assertions.assertNotNull;

import java.sql.DriverManager;
import org.junit.jupiter.api.Test;

/** Checks that the database drivers Paper ships are found by URL alone, the way connection pools look them up. */
class DatabaseDriversTest {

    @Test
    void driversPaperShipsAreFoundByUrl() throws Exception {
        assertNotNull(DriverManager.getDriver("jdbc:mysql://localhost:3306/?useSSL=false"));
        assertNotNull(DriverManager.getDriver("jdbc:sqlite:plugins/test.db"));
    }
}
