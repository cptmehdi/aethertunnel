package com.aethertunnel.vpn;

import android.util.Log;

import java.io.ByteArrayOutputStream;
import java.io.Closeable;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.net.SocketAddress;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * Local SOCKS5 splitter for Firefox mode.
 *
 * <p>Mozilla's proxy carries only TCP 80/443/8080/8443 and UDP
 * 80/443/3478/8080/8443/49152-65534. hev-socks5-tunnel has one upstream only,
 * so hev points at this router. Web ports go to the Firefox core's TUN
 * listener (through Mozilla). Every other port (games, voice chat) connects
 * direct, because Cloudflare WARP is blocked or unstable on the networks
 * Firefox mode is built for.
 */
final class PortRouter {
    static final int PREFERRED_PORT = 1830;
    private static final String TAG = "AetherVPN";
    private static final int MAX_UDP = 65535;
    private static final byte[] SUCCESS = {5, 0, 0, 1, 0, 0, 0, 0, 0, 0};

    private final int corePort;
    private final String coreUser;
    private final String corePass;

    private volatile boolean running;
    private ServerSocket server;
    private volatile int port;
    private final List<Closeable> open = Collections.synchronizedList(new ArrayList<Closeable>());
    private final List<UdpSession> udpSessions = new CopyOnWriteArrayList<UdpSession>();

    PortRouter(int corePort, String coreUser, String corePass) {
        this.corePort = corePort;
        this.coreUser = coreUser == null ? "" : coreUser;
        this.corePass = corePass == null ? "" : corePass;
    }

    int port() {
        return port;
    }

    /** True when Mozilla's proxy carries this destination. */
    static boolean webPort(boolean udp, int port) {
        if (port == 80 || port == 443 || port == 8080 || port == 8443) return true;
        if (!udp) return false;
        return port == 3478 || (port >= 49152 && port <= 65534);
    }

    void start() throws IOException {
        ServerSocket ss = null;
        IOException last = null;
        for (int i = 0; i < 20; i++) {
            int candidate = PREFERRED_PORT + i;
            ServerSocket probe = new ServerSocket();
            try {
                probe.setReuseAddress(true);
                probe.bind(new InetSocketAddress(InetAddress.getByName("127.0.0.1"), candidate), 64);
                ss = probe;
                port = candidate;
                break;
            } catch (IOException e) {
                last = e;
                closeQuietly(probe);
            }
        }
        if (ss == null) throw last != null ? last : new IOException("no free local port");
        server = ss;
        running = true;
        Thread accept = new Thread(this::acceptLoop, "port-router");
        accept.setDaemon(true);
        accept.start();
        Log.i(TAG, "port router on 127.0.0.1:" + port + " -> core " + corePort + " (other ports direct)");
    }

    void stop() {
        running = false;
        ServerSocket ss = server;
        server = null;
        closeQuietly(ss);
        synchronized (open) {
            for (Closeable c : open) closeQuietly(c);
            open.clear();
        }
        for (UdpSession s : udpSessions) s.close();
        udpSessions.clear();
    }

    private void acceptLoop() {
        while (running) {
            Socket client;
            try {
                client = server.accept();
            } catch (IOException e) {
                if (!running) break;
                continue;
            }
            Thread t = new Thread(() -> handleClient(client), "port-router-tcp");
            t.setDaemon(true);
            t.start();
        }
    }

    private void handleClient(Socket client) {
        track(client);
        try {
            client.setTcpNoDelay(true);
            InputStream cin = client.getInputStream();
            OutputStream cout = client.getOutputStream();
            acceptGreeting(cin, cout);
            int ver = cin.read();
            int cmd = cin.read();
            cin.read(); // reserved
            if (ver != 5) throw new IOException("bad SOCKS version");
            Addr addr = Addr.read(cin);
            if (cmd == 1) {
                handleConnect(cin, cout, addr);
            } else if (cmd == 3) {
                handleAssociate(client, cout, cin);
            } else {
                cout.write(new byte[]{5, 7, 0, 1, 0, 0, 0, 0, 0, 0});
                cout.flush();
            }
        } catch (IOException ignored) {
        } finally {
            release(client);
            closeQuietly(client);
        }
    }

    private void handleConnect(InputStream cin, OutputStream cout, Addr addr) throws IOException {
        boolean web = webPort(false, addr.port);
        Socket upstream;
        boolean viaSocks;
        String route;
        if (web) {
            upstream = socksConnect(corePort, coreUser, corePass);
            viaSocks = true;
            route = "core";
        } else {
            // Game and voice ports do not ride Mozilla; send them direct.
            upstream = connectDirect(addr);
            viaSocks = false;
            route = "direct";
        }
        track(upstream);
        try {
            if (viaSocks) {
                upstream.setSoTimeout(5000);
                OutputStream uout = upstream.getOutputStream();
                byte[] req = new byte[3 + addr.raw.length];
                req[0] = 5;
                req[1] = 1;
                System.arraycopy(addr.raw, 0, req, 3, addr.raw.length);
                uout.write(req);
                uout.flush();
                readSocksReply(upstream.getInputStream());
            }
            upstream.setSoTimeout(0);
            Log.i(TAG, "tcp " + addr.host + ":" + addr.port + " via " + route);
            cout.write(SUCCESS);
            cout.flush();

            final Socket up = upstream;
            final OutputStream upOut = up.getOutputStream();
            Thread back = new Thread(() -> {
                try {
                    copy(cin, upOut);
                    try {
                        up.shutdownOutput();
                    } catch (IOException ignored) {
                    }
                } catch (IOException ignored) {
                }
            }, "port-router-up");
            back.setDaemon(true);
            back.start();
            copy(up.getInputStream(), cout);
            try {
                back.join(300);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        } finally {
            release(upstream);
            closeQuietly(upstream);
        }
    }

    private void handleAssociate(Socket client, OutputStream cout, InputStream cin) throws IOException {
        DatagramSocket udp = new DatagramSocket(new InetSocketAddress(InetAddress.getByName("127.0.0.1"), 0));
        track(udp);
        UdpSession session = new UdpSession(udp);
        udpSessions.add(session);
        int local = udp.getLocalPort();
        cout.write(new byte[]{5, 0, 0, 1, 127, 0, 0, 1, (byte) (local >> 8), (byte) local});
        cout.flush();
        Thread reader = new Thread(session::readLoop, "port-router-udp");
        reader.setDaemon(true);
        reader.start();
        try {
            byte[] scratch = new byte[64];
            while (cin.read(scratch) >= 0) {
                // Hold the association open until hev closes the control link.
            }
        } catch (IOException ignored) {
        } finally {
            udpSessions.remove(session);
            session.close();
        }
    }

    private Socket connectDirect(Addr addr) throws IOException {
        InetAddress ip = InetAddress.getByName(addr.host);
        Socket s = new Socket();
        try {
            s.connect(new InetSocketAddress(ip, addr.port), 5000);
            s.setTcpNoDelay(true);
            return s;
        } catch (IOException e) {
            closeQuietly(s);
            throw e;
        }
    }

    private void track(Closeable c) {
        open.add(c);
    }

    private void release(Closeable c) {
        open.remove(c);
    }

    private interface PacketSink {
        void onPacket(byte[] data, int length);
    }

    /** One hev UDP association: one local UDP socket, one hev peer address. */
    private final class UdpSession {
        final DatagramSocket socket;
        volatile SocketAddress clientAddr;
        private final Map<String, InetAddress> lookup = new ConcurrentHashMap<String, InetAddress>();
        private DatagramSocket directSocket;
        private SocksUdpLink coreLink;
        private boolean closed;

        UdpSession(DatagramSocket socket) {
            this.socket = socket;
        }

        void readLoop() {
            byte[] buf = new byte[MAX_UDP];
            while (!socket.isClosed()) {
                try {
                    DatagramPacket p = new DatagramPacket(buf, buf.length);
                    socket.receive(p);
                    if (clientAddr == null) clientAddr = p.getSocketAddress();
                    int length = p.getLength();
                    if (length < 7) continue;
                    if (buf[2] != 0) continue; // fragments are not supported
                    byte[] data = Arrays.copyOf(buf, length);
                    Addr dest;
                    try {
                        dest = Addr.parse(data, 3);
                    } catch (IOException e) {
                        continue;
                    }
                    if (dest.port <= 0) continue;
                    int payloadOffset = 3 + dest.raw.length;
                    if (webPort(true, dest.port)) {
                        coreSend(data, length);
                    } else {
                        directSend(dest, data, payloadOffset);
                    }
                } catch (IOException e) {
                    break;
                }
            }
        }

        private synchronized void coreSend(byte[] data, int length) {
            if (closed) return;
            if (coreLink == null) {
                coreLink = new SocksUdpLink("core", corePort, coreUser, corePass, new PacketSink() {
                    @Override
                    public void onPacket(byte[] packet, int packetLength) {
                        UdpSession.this.deliver(packet, packetLength);
                    }
                });
            }
            coreLink.send(data, length);
        }

        private synchronized void directSend(Addr dest, byte[] packet, int payloadOffset) {
            if (closed) return;
            try {
                InetAddress ip = lookup.get(dest.host);
                if (ip == null) {
                    ip = InetAddress.getByName(dest.host);
                    if (dest.atyp == 3) lookup.put(dest.host, ip);
                }
                if (directSocket == null) {
                    final DatagramSocket s = new DatagramSocket();
                    directSocket = s;
                    track(s);
                    Thread reader = new Thread(() -> directReadLoop(s), "port-router-direct-udp");
                    reader.setDaemon(true);
                    reader.start();
                }
                int length = packet.length - payloadOffset;
                if (length < 0) return;
                directSocket.send(new DatagramPacket(packet, payloadOffset, length, ip, dest.port));
            } catch (IOException ignored) {
            }
        }

        private void directReadLoop(DatagramSocket s) {
            byte[] buf = new byte[MAX_UDP];
            while (!s.isClosed()) {
                try {
                    DatagramPacket p = new DatagramPacket(buf, buf.length);
                    s.receive(p);
                    byte[] reply = buildPacket(p.getAddress(), p.getPort(), p.getData(), p.getOffset(), p.getLength());
                    deliver(reply, reply.length);
                } catch (IOException e) {
                    break;
                }
            }
        }

        void deliver(byte[] data, int length) {
            SocketAddress to = clientAddr;
            if (to == null || closed) return;
            try {
                socket.send(new DatagramPacket(data, length, to));
            } catch (IOException ignored) {
            }
        }

        synchronized void close() {
            closed = true;
            release(socket);
            closeQuietly(socket);
            if (directSocket != null) {
                release(directSocket);
                closeQuietly(directSocket);
                directSocket = null;
            }
            if (coreLink != null) {
                coreLink.close();
                coreLink = null;
            }
        }
    }

    /** A SOCKS5 UDP association to one upstream (the core listener or WARP). */
    private final class SocksUdpLink {
        final String tag;
        final int port;
        final String user;
        final String pass;
        final PacketSink sink;
        private Socket ctrl;
        private DatagramSocket udp;
        private long failedAt;

        SocksUdpLink(String tag, int port, String user, String pass, PacketSink sink) {
            this.tag = tag;
            this.port = port;
            this.user = user;
            this.pass = pass;
            this.sink = sink;
        }

        synchronized boolean ensureOpen() {
            if (udp != null && !udp.isClosed()) return true;
            if (port <= 0) return false;
            long now = System.currentTimeMillis();
            if (failedAt != 0 && now - failedAt < 1500L) return false;
            Socket c = null;
            DatagramSocket d = null;
            try {
                c = socksConnect(port, user, pass);
                OutputStream out = c.getOutputStream();
                out.write(new byte[]{5, 3, 0, 1, 0, 0, 0, 0, 0, 0});
                out.flush();
                Addr bind = readSocksReply(c.getInputStream());
                c.setSoTimeout(0);
                String host = bind.host;
                if (host == null || host.isEmpty() || host.equals("0.0.0.0") || host.equals("::")) {
                    host = "127.0.0.1";
                }
                InetSocketAddress relay = new InetSocketAddress(InetAddress.getByName(host), bind.port);
                d = new DatagramSocket();
                d.connect(relay);
                ctrl = c;
                udp = d;
                failedAt = 0;
                track(c);
                track(d);
                final Socket control = c;
                final DatagramSocket socket = d;
                Thread reader = new Thread(() -> readLoop(control, socket), "port-router-" + tag + "-udp");
                reader.setDaemon(true);
                reader.start();
                Thread watch = new Thread(() -> watchControl(control, socket), "port-router-" + tag + "-ctrl");
                watch.setDaemon(true);
                watch.start();
                Log.i(TAG, "udp via " + tag + " on " + relay);
                return true;
            } catch (IOException e) {
                if (c != null) closeQuietly(c);
                if (d != null) closeQuietly(d);
                failedAt = System.currentTimeMillis();
                return false;
            }
        }

        synchronized boolean send(byte[] data, int length) {
            if (!ensureOpen()) return false;
            try {
                udp.send(new DatagramPacket(data, length));
                return true;
            } catch (IOException e) {
                close();
                return false;
            }
        }

        private void readLoop(Socket control, DatagramSocket socket) {
            byte[] buf = new byte[MAX_UDP];
            while (!socket.isClosed()) {
                try {
                    DatagramPacket p = new DatagramPacket(buf, buf.length);
                    socket.receive(p);
                    sink.onPacket(Arrays.copyOf(p.getData(), p.getLength()), p.getLength());
                } catch (IOException e) {
                    break;
                }
            }
            synchronized (this) {
                if (udp == socket) close();
            }
        }

        /** Drops the association as soon as its control link closes. */
        private void watchControl(Socket control, DatagramSocket socket) {
            try {
                InputStream in = control.getInputStream();
                byte[] buf = new byte[64];
                while (in.read(buf) >= 0) {
                    // The upstream sends nothing here; EOF means the association ended.
                }
            } catch (IOException ignored) {
            }
            synchronized (this) {
                if (ctrl == control) close();
            }
        }

        synchronized void close() {
            if (ctrl != null) {
                release(ctrl);
                closeQuietly(ctrl);
                ctrl = null;
            }
            if (udp != null) {
                release(udp);
                closeQuietly(udp);
                udp = null;
            }
        }
    }

    private static byte[] buildPacket(InetAddress src, int srcPort, byte[] payload, int offset, int length) {
        byte[] ip = src.getAddress();
        int head = 4 + ip.length + 2;
        byte[] out = new byte[head + length];
        out[3] = (byte) (ip.length == 4 ? 1 : 4);
        System.arraycopy(ip, 0, out, 4, ip.length);
        int p = 4 + ip.length;
        out[p++] = (byte) (srcPort >> 8);
        out[p++] = (byte) srcPort;
        System.arraycopy(payload, offset, out, head, length);
        return out;
    }

    private static void acceptGreeting(InputStream in, OutputStream out) throws IOException {
        byte[] head = readN(in, 2);
        if (head[0] != 5) throw new IOException("bad SOCKS version");
        int count = head[1] & 0xff;
        byte[] methods = readN(in, count);
        boolean noAuth = false;
        boolean userPass = false;
        for (int i = 0; i < count; i++) {
            if (methods[i] == 0) noAuth = true;
            if (methods[i] == 2) userPass = true;
        }
        if (noAuth) {
            out.write(new byte[]{5, 0});
            out.flush();
        } else if (userPass) {
            out.write(new byte[]{5, 2});
            out.flush();
            byte[] ver = readN(in, 1);
            if (ver[0] != 1) throw new IOException("bad auth version");
            int ulen = readN(in, 1)[0] & 0xff;
            readN(in, ulen);
            int plen = readN(in, 1)[0] & 0xff;
            readN(in, plen);
            out.write(new byte[]{1, 0});
            out.flush();
        } else {
            out.write(new byte[]{5, (byte) 0xff});
            out.flush();
            throw new IOException("no acceptable SOCKS method");
        }
    }

    private static Socket socksConnect(int port, String user, String pass) throws IOException {
        Socket s = new Socket();
        boolean ok = false;
        try {
            s.connect(new InetSocketAddress(InetAddress.getByName("127.0.0.1"), port), 1500);
            s.setTcpNoDelay(true);
            s.setSoTimeout(5000);
            InputStream in = s.getInputStream();
            OutputStream out = s.getOutputStream();
            boolean withAuth = user != null && !user.isEmpty();
            out.write(new byte[]{5, 1, (byte) (withAuth ? 2 : 0)});
            out.flush();
            byte[] greet = readN(in, 2);
            if (greet[0] != 5) throw new IOException("bad SOCKS version");
            int method = greet[1] & 0xff;
            if (method == 2) {
                byte[] u = user == null ? new byte[0] : user.getBytes(StandardCharsets.UTF_8);
                byte[] p = pass == null ? new byte[0] : pass.getBytes(StandardCharsets.UTF_8);
                ByteArrayOutputStream auth = new ByteArrayOutputStream();
                auth.write(1);
                auth.write(u.length);
                auth.write(u);
                auth.write(p.length);
                auth.write(p);
                out.write(auth.toByteArray());
                out.flush();
                byte[] a = readN(in, 2);
                if (a[1] != 0) throw new IOException("SOCKS authentication failed");
            } else if (method != 0) {
                throw new IOException("no acceptable SOCKS method");
            }
            ok = true;
            return s;
        } finally {
            if (!ok) closeQuietly(s);
        }
    }

    private static Addr readSocksReply(InputStream in) throws IOException {
        byte[] head = readN(in, 2);
        if (head[0] != 5) throw new IOException("bad SOCKS reply");
        if (head[1] != 0) throw new IOException("SOCKS request failed: " + (head[1] & 0xff));
        readN(in, 1); // reserved
        return Addr.read(in);
    }

    private static byte[] readN(InputStream in, int n) throws IOException {
        byte[] buf = new byte[n];
        int off = 0;
        while (off < n) {
            int r = in.read(buf, off, n - off);
            if (r < 0) throw new EOFException();
            off += r;
        }
        return buf;
    }

    private static void copy(InputStream in, OutputStream out) throws IOException {
        byte[] buf = new byte[16384];
        int n;
        while ((n = in.read(buf)) >= 0) {
            if (n > 0) out.write(buf, 0, n);
        }
        out.flush();
    }

    private static void closeQuietly(Closeable c) {
        if (c == null) return;
        try {
            c.close();
        } catch (IOException ignored) {
        }
    }

    private static int readPort(InputStream in, int b0, int b1) {
        return ((b0 & 0xff) << 8) | (b1 & 0xff);
    }

    /** A SOCKS5 destination address (ATYP + ADDR + PORT) in wire form. */
    static final class Addr {
        final int atyp;
        final byte[] raw;
        final String host;
        final int port;

        private Addr(int atyp, byte[] raw, String host, int port) {
            this.atyp = atyp;
            this.raw = raw;
            this.host = host;
            this.port = port;
        }

        static Addr read(InputStream in) throws IOException {
            int atyp = in.read();
            if (atyp < 0) throw new EOFException();
            if (atyp == 1) {
                byte[] ip = readN(in, 4);
                byte[] pb = readN(in, 2);
                return fromIp(1, ip, readPort(in, pb[0], pb[1]));
            }
            if (atyp == 4) {
                byte[] ip = readN(in, 16);
                byte[] pb = readN(in, 2);
                return fromIp(4, ip, readPort(in, pb[0], pb[1]));
            }
            if (atyp == 3) {
                int len = in.read();
                if (len < 0) throw new EOFException();
                byte[] name = readN(in, len);
                byte[] pb = readN(in, 2);
                int port = readPort(in, pb[0], pb[1]);
                byte[] raw = new byte[4 + len];
                raw[0] = 3;
                raw[1] = (byte) len;
                System.arraycopy(name, 0, raw, 2, len);
                raw[2 + len] = pb[0];
                raw[3 + len] = pb[1];
                return new Addr(3, raw, new String(name, StandardCharsets.UTF_8), port);
            }
            throw new IOException("bad address type " + atyp);
        }

        static Addr parse(byte[] data, int offset) throws IOException {
            if (offset >= data.length) throw new IOException("short address");
            int atyp = data[offset] & 0xff;
            if (atyp == 1 && offset + 7 <= data.length) {
                byte[] ip = Arrays.copyOfRange(data, offset + 1, offset + 5);
                int port = ((data[offset + 5] & 0xff) << 8) | (data[offset + 6] & 0xff);
                return fromIp(1, ip, port);
            }
            if (atyp == 4 && offset + 19 <= data.length) {
                byte[] ip = Arrays.copyOfRange(data, offset + 1, offset + 17);
                int port = ((data[offset + 17] & 0xff) << 8) | (data[offset + 18] & 0xff);
                return fromIp(4, ip, port);
            }
            if (atyp == 3 && offset + 2 <= data.length) {
                int len = data[offset + 1] & 0xff;
                if (offset + 4 + len <= data.length) {
                    byte[] name = Arrays.copyOfRange(data, offset + 2, offset + 2 + len);
                    int port = ((data[offset + 2 + len] & 0xff) << 8) | (data[offset + 3 + len] & 0xff);
                    byte[] raw = Arrays.copyOfRange(data, offset, offset + 4 + len);
                    return new Addr(3, raw, new String(name, StandardCharsets.UTF_8), port);
                }
            }
            throw new IOException("bad address");
        }

        private static Addr fromIp(int atyp, byte[] ip, int port) throws IOException {
            byte[] raw = new byte[1 + ip.length + 2];
            raw[0] = (byte) atyp;
            System.arraycopy(ip, 0, raw, 1, ip.length);
            raw[1 + ip.length] = (byte) (port >> 8);
            raw[2 + ip.length] = (byte) port;
            String host = InetAddress.getByAddress(ip).getHostAddress();
            return new Addr(atyp, raw, host, port);
        }
    }
}
