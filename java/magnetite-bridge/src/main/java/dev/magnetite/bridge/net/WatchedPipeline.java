package dev.magnetite.bridge.net;

import io.netty.channel.Channel;
import io.netty.channel.ChannelFuture;
import io.netty.channel.ChannelHandler;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelPipeline;
import io.netty.channel.ChannelProgressivePromise;
import io.netty.channel.ChannelPromise;
import io.netty.util.concurrent.EventExecutorGroup;
import java.net.SocketAddress;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;
import org.jspecify.annotations.Nullable;

/** The pipeline plugins get from a player channel. */
@SuppressWarnings("deprecation")
public final class WatchedPipeline implements ChannelPipeline {

    private final ChannelPipeline real;
    private final Consumer<@Nullable String> added;

    WatchedPipeline(ChannelPipeline real, Consumer<@Nullable String> added) {
        this.real = real;
        this.added = added;
    }

    @Override
    public ChannelPipeline addFirst(String name, ChannelHandler handler) {
        real.addFirst(name, handler);
        added.accept(name);
        return this;
    }

    @Override
    public ChannelPipeline addFirst(EventExecutorGroup group, String name, ChannelHandler handler) {
        real.addFirst(group, name, handler);
        added.accept(name);
        return this;
    }

    @Override
    public ChannelPipeline addLast(String name, ChannelHandler handler) {
        real.addLast(name, handler);
        added.accept(name);
        return this;
    }

    @Override
    public ChannelPipeline addLast(EventExecutorGroup group, String name, ChannelHandler handler) {
        real.addLast(group, name, handler);
        added.accept(name);
        return this;
    }

    @Override
    public ChannelPipeline addBefore(String baseName, String name, ChannelHandler handler) {
        real.addBefore(baseName, name, handler);
        added.accept(name);
        return this;
    }

    @Override
    public ChannelPipeline addBefore(EventExecutorGroup group, String baseName, String name, ChannelHandler handler) {
        real.addBefore(group, baseName, name, handler);
        added.accept(name);
        return this;
    }

    @Override
    public ChannelPipeline addAfter(String baseName, String name, ChannelHandler handler) {
        real.addAfter(baseName, name, handler);
        added.accept(name);
        return this;
    }

    @Override
    public ChannelPipeline addAfter(EventExecutorGroup group, String baseName, String name, ChannelHandler handler) {
        real.addAfter(group, baseName, name, handler);
        added.accept(name);
        return this;
    }

    @Override
    public ChannelPipeline addFirst(ChannelHandler... handlers) {
        real.addFirst(handlers);
        added.accept(null);
        return this;
    }

    @Override
    public ChannelPipeline addFirst(EventExecutorGroup group, ChannelHandler... handlers) {
        real.addFirst(group, handlers);
        added.accept(null);
        return this;
    }

    @Override
    public ChannelPipeline addLast(ChannelHandler... handlers) {
        real.addLast(handlers);
        added.accept(null);
        return this;
    }

    @Override
    public ChannelPipeline addLast(EventExecutorGroup group, ChannelHandler... handlers) {
        real.addLast(group, handlers);
        added.accept(null);
        return this;
    }

    @Override
    public ChannelPipeline replace(ChannelHandler oldHandler, String newName, ChannelHandler newHandler) {
        real.replace(oldHandler, newName, newHandler);
        added.accept(newName);
        return this;
    }

    @Override
    public ChannelHandler replace(String oldName, String newName, ChannelHandler newHandler) {
        ChannelHandler result = real.replace(oldName, newName, newHandler);
        added.accept(newName);
        return result;
    }

    @Override
    public <T extends ChannelHandler> T replace(Class<T> oldHandlerType, String newName, ChannelHandler newHandler) {
        T result = real.replace(oldHandlerType, newName, newHandler);
        added.accept(newName);
        return result;
    }

    @Override
    public ChannelPipeline remove(ChannelHandler handler) {
        real.remove(handler);
        return this;
    }

    @Override
    public ChannelHandler remove(String name) {
        return real.remove(name);
    }

    @Override
    public <T extends ChannelHandler> T remove(Class<T> handlerType) {
        return real.remove(handlerType);
    }

    @Override
    public ChannelHandler removeFirst() {
        return real.removeFirst();
    }

    @Override
    public ChannelHandler removeLast() {
        return real.removeLast();
    }

    @Override
    public ChannelHandler first() {
        return real.first();
    }

    @Override
    public ChannelHandlerContext firstContext() {
        return real.firstContext();
    }

    @Override
    public ChannelHandler last() {
        return real.last();
    }

    @Override
    public ChannelHandlerContext lastContext() {
        return real.lastContext();
    }

    @Override
    public ChannelHandler get(String name) {
        return real.get(name);
    }

    @Override
    public <T extends ChannelHandler> T get(Class<T> handlerType) {
        return real.get(handlerType);
    }

    @Override
    public ChannelHandlerContext context(ChannelHandler handler) {
        return real.context(handler);
    }

    @Override
    public ChannelHandlerContext context(String name) {
        return real.context(name);
    }

    @Override
    public ChannelHandlerContext context(Class<? extends ChannelHandler> handlerType) {
        return real.context(handlerType);
    }

    @Override
    public Channel channel() {
        return real.channel();
    }

    @Override
    public List<String> names() {
        return real.names();
    }

    @Override
    public Map<String, ChannelHandler> toMap() {
        return real.toMap();
    }

    @Override
    public ChannelPipeline fireChannelRegistered() {
        real.fireChannelRegistered();
        return this;
    }

    @Override
    public ChannelPipeline fireChannelUnregistered() {
        real.fireChannelUnregistered();
        return this;
    }

    @Override
    public ChannelPipeline fireChannelActive() {
        real.fireChannelActive();
        return this;
    }

    @Override
    public ChannelPipeline fireChannelInactive() {
        real.fireChannelInactive();
        return this;
    }

    @Override
    public ChannelPipeline fireExceptionCaught(Throwable cause) {
        real.fireExceptionCaught(cause);
        return this;
    }

    @Override
    public ChannelPipeline fireUserEventTriggered(Object event) {
        real.fireUserEventTriggered(event);
        return this;
    }

    @Override
    public ChannelPipeline fireChannelRead(Object msg) {
        real.fireChannelRead(msg);
        return this;
    }

    @Override
    public ChannelPipeline fireChannelReadComplete() {
        real.fireChannelReadComplete();
        return this;
    }

    @Override
    public ChannelPipeline fireChannelWritabilityChanged() {
        real.fireChannelWritabilityChanged();
        return this;
    }

    @Override
    public ChannelPipeline flush() {
        real.flush();
        return this;
    }

    @Override
    public ChannelFuture bind(SocketAddress localAddress) {
        return real.bind(localAddress);
    }

    @Override
    public ChannelFuture connect(SocketAddress remoteAddress) {
        return real.connect(remoteAddress);
    }

    @Override
    public ChannelFuture connect(SocketAddress remoteAddress, SocketAddress localAddress) {
        return real.connect(remoteAddress, localAddress);
    }

    @Override
    public ChannelFuture disconnect() {
        return real.disconnect();
    }

    @Override
    public ChannelFuture close() {
        return real.close();
    }

    @Override
    public ChannelFuture deregister() {
        return real.deregister();
    }

    @Override
    public ChannelFuture bind(SocketAddress localAddress, ChannelPromise promise) {
        return real.bind(localAddress, promise);
    }

    @Override
    public ChannelFuture connect(SocketAddress remoteAddress, ChannelPromise promise) {
        return real.connect(remoteAddress, promise);
    }

    @Override
    public ChannelFuture connect(SocketAddress remoteAddress, SocketAddress localAddress, ChannelPromise promise) {
        return real.connect(remoteAddress, localAddress, promise);
    }

    @Override
    public ChannelFuture disconnect(ChannelPromise promise) {
        return real.disconnect(promise);
    }

    @Override
    public ChannelFuture close(ChannelPromise promise) {
        return real.close(promise);
    }

    @Override
    public ChannelFuture deregister(ChannelPromise promise) {
        return real.deregister(promise);
    }

    @Override
    public ChannelPipeline read() {
        real.read();
        return this;
    }

    @Override
    public ChannelFuture write(Object msg) {
        return real.write(msg);
    }

    @Override
    public ChannelFuture write(Object msg, ChannelPromise promise) {
        return real.write(msg, promise);
    }

    @Override
    public ChannelFuture writeAndFlush(Object msg, ChannelPromise promise) {
        return real.writeAndFlush(msg, promise);
    }

    @Override
    public ChannelFuture writeAndFlush(Object msg) {
        return real.writeAndFlush(msg);
    }

    @Override
    public ChannelPromise newPromise() {
        return real.newPromise();
    }

    @Override
    public ChannelProgressivePromise newProgressivePromise() {
        return real.newProgressivePromise();
    }

    @Override
    public ChannelFuture newSucceededFuture() {
        return real.newSucceededFuture();
    }

    @Override
    public ChannelFuture newFailedFuture(Throwable cause) {
        return real.newFailedFuture(cause);
    }

    @Override
    public ChannelPromise voidPromise() {
        return real.voidPromise();
    }

    @Override
    public Iterator<Map.Entry<String, ChannelHandler>> iterator() {
        return real.iterator();
    }

    @Override
    public String toString() {
        return real.toString();
    }
}
