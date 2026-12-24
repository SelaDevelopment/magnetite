package dev.magnetite.bridge.scheduler;

/** A thread that runs async code of plugins. */
public final class AsyncThread extends Thread {

    /** Creates a daemon thread. */
    public AsyncThread(Runnable work, String name) {
        super(work, name);
        setDaemon(true);
    }
}
