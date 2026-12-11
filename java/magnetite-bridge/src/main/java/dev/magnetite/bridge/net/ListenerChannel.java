package dev.magnetite.bridge.net;

import io.netty.channel.AbstractServerChannel;
import io.netty.channel.ChannelConfig;
import io.netty.channel.DefaultChannelConfig;
import io.netty.channel.EventLoop;
import java.net.InetSocketAddress;
import java.net.SocketAddress;

/** The listening channel of the server. */
public final class ListenerChannel extends AbstractServerChannel {

    /** Name of the acceptor at the end of the pipeline. */
    public static final String ACCEPTOR = "magnetite_acceptor";

    private final ChannelConfig config;
    private final InetSocketAddress local;
    private volatile boolean open = true;

    /** Creates the channel. It still has to be registered with an event loop. */
    public ListenerChannel(InetSocketAddress local) {
        this.local = local;
        this.config = new DefaultChannelConfig(this);
    }

    /** Tells whether a plugin added a handler, so new connections must pass through Java. */
    public boolean isHooked() {
        // The names list of Netty 4.2 also holds the tail, the map only the handlers.
        for (String name : pipeline().toMap().keySet()) {
            if (!name.equals(ACCEPTOR)) {
                return true;
            }
        }
        return false;
    }

    @Override
    public ChannelConfig config() {
        return config;
    }

    @Override
    public boolean isOpen() {
        return open;
    }

    @Override
    public boolean isActive() {
        return open;
    }

    @Override
    public InetSocketAddress localAddress() {
        return local;
    }

    @Override
    protected boolean isCompatible(EventLoop loop) {
        return true;
    }

    @Override
    protected SocketAddress localAddress0() {
        return local;
    }

    @Override
    protected void doBind(SocketAddress localAddress) {
        // Rust owns the listener.
    }

    @Override
    protected void doClose() {
        open = false;
    }

    @Override
    protected void doBeginRead() {
        // Rust offers connections, there is nothing to accept here.
    }

    @Override
    public String toString() {
        return "ListenerChannel[" + local + "]";
    }
}
