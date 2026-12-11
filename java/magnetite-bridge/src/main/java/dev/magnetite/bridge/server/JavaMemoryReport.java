package dev.magnetite.bridge.server;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import io.netty.util.internal.PlatformDependent;
import java.lang.management.BufferPoolMXBean;
import java.lang.management.ManagementFactory;
import java.lang.management.MemoryMXBean;
import java.lang.management.MemoryUsage;

// Tells Rust once a second how much memory the JVM holds, for the memory command.
final class JavaMemoryReport {
    static final int JAVA_MEMORY = 163;
    private static final int EVERY = 20;
    private static final MemoryMXBean MEMORY = ManagementFactory.getMemoryMXBean();

    private JavaMemoryReport() {}

    static void tick(long tick) {
        if (tick % EVERY != 0 || !HostCall.available()) {
            return;
        }
        MemoryUsage heap = MEMORY.getHeapMemoryUsage();
        MemoryUsage nonHeap = MEMORY.getNonHeapMemoryUsage();
        byte[] report = new Wire.Writer()
                .i64(heap.getUsed())
                .i64(heap.getCommitted())
                .i64(heap.getMax())
                .i64(nonHeap.getCommitted())
                .i64(buffers())
                .toBytes();
        HostCall.call(JAVA_MEMORY, 0, report);
    }

    // Direct and mapped buffers, plus Netty memory the JVM pools do not count.
    private static long buffers() {
        long total = 0;
        for (BufferPoolMXBean pool : ManagementFactory.getPlatformMXBeans(BufferPoolMXBean.class)) {
            total += Math.max(0, pool.getMemoryUsed());
        }
        return total + Math.max(0, PlatformDependent.usedDirectMemory());
    }
}
