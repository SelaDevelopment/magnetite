package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.VersionHistoryManager;
import io.papermc.paper.configuration.GlobalConfiguration;
import org.junit.jupiter.api.Test;

/** Checks the Paper classes that plugins look up by name. */
class PaperNamesTest {

    @Test
    void theVersionDataTakesValues() {
        VersionHistoryManager.VersionData data = new VersionHistoryManager.VersionData();
        data.setOldVersion("1");
        data.setCurrentVersion("2");
        assertEquals("1", data.getOldVersion());
        assertEquals("2", data.getCurrentVersion());
    }

    @Test
    void thePublicSettingsAreFieldsLikeOnPaper() throws ReflectiveOperationException {
        GlobalConfiguration settings = GlobalConfiguration.get();
        assertSame(settings, GlobalConfiguration.class.getMethod("get").invoke(null));
        Object proxies = GlobalConfiguration.class.getField("proxies").get(settings);
        Object modern = proxies.getClass().getField("velocity").get(proxies);
        assertEquals(false, modern.getClass().getField("enabled").get(modern));
        assertTrue((boolean) modern.getClass().getField("onlineMode").get(modern));
        assertEquals(boolean.class, proxies.getClass().getMethod("isProxyOnlineMode").getReturnType());
    }
}
