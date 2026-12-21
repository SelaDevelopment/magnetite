package dev.magnetite.bridge.net;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import io.netty.channel.IoHandle;
import io.netty.channel.IoHandler;
import io.netty.channel.IoHandlerContext;
import io.netty.channel.IoRegistration;
import io.netty.channel.MultiThreadIoEventLoopGroup;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import org.junit.jupiter.api.Test;

class SleepyHandlerTest {

    @Test
    void noTaskWaitsForASleepingThread() throws Exception {
        MultiThreadIoEventLoopGroup group = new MultiThreadIoEventLoopGroup(1, SleepyHandler.newFactory());
        try {
            for (int i = 0; i < 20_000; i++) {
                CountDownLatch ran = new CountDownLatch(1);
                group.execute(ran::countDown);
                assertTrue(ran.await(10, TimeUnit.SECONDS));
            }
        } finally {
            group.shutdownGracefully(0, 1, TimeUnit.SECONDS).await();
        }
    }

    @Test
    void onlyASleepingThreadIsWoken() {
        int[] woken = {0};
        SleepyHandler[] made = new SleepyHandler[1];
        SleepyHandler handler = new SleepyHandler(new IoHandler() {
            @Override
            public int run(IoHandlerContext context) {
                made[0].wakeup();
                made[0].wakeup();
                return 0;
            }

            @Override
            public IoRegistration register(IoHandle handle) {
                throw new UnsupportedOperationException();
            }

            @Override
            public void wakeup() {
                woken[0]++;
            }

            @Override
            public boolean isCompatible(Class<? extends IoHandle> type) {
                return false;
            }
        });
        made[0] = handler;
        handler.wakeup();
        assertEquals(0, woken[0]);
        handler.run(null);
        assertEquals(1, woken[0]);
        handler.wakeup();
        assertEquals(1, woken[0]);
    }
}
