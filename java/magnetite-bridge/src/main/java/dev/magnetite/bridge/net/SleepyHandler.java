package dev.magnetite.bridge.net;

import io.netty.channel.IoHandle;
import io.netty.channel.IoHandler;
import io.netty.channel.IoHandlerContext;
import io.netty.channel.IoHandlerFactory;
import io.netty.channel.IoRegistration;
import io.netty.channel.local.LocalIoHandler;
import java.util.concurrent.atomic.AtomicBoolean;

/** Wakes a network thread only while it sleeps. Waking one that runs costs a system call for nothing. */
final class SleepyHandler implements IoHandler {

    private final IoHandler handler;
    // Set before the thread looks for tasks a last time.
    private final AtomicBoolean sleeps = new AtomicBoolean();

    SleepyHandler(IoHandler handler) {
        this.handler = handler;
    }

    /** Makes handlers for local channels. */
    static IoHandlerFactory newFactory() {
        IoHandlerFactory local = LocalIoHandler.newFactory();
        return executor -> new SleepyHandler(local.newHandler(executor));
    }

    @Override
    public void initialize() {
        handler.initialize();
    }

    @Override
    public int run(IoHandlerContext context) {
        sleeps.set(true);
        try {
            return handler.run(context);
        } finally {
            sleeps.set(false);
        }
    }

    @Override
    public void wakeup() {
        if (sleeps.get() && sleeps.compareAndSet(true, false)) {
            handler.wakeup();
        }
    }

    @Override
    public IoRegistration register(IoHandle handle) throws Exception {
        return handler.register(handle);
    }

    @Override
    public boolean isCompatible(Class<? extends IoHandle> type) {
        return handler.isCompatible(type);
    }

    @Override
    public void prepareToDestroy() {
        handler.prepareToDestroy();
    }

    @Override
    public void destroy() {
        handler.destroy();
    }
}
