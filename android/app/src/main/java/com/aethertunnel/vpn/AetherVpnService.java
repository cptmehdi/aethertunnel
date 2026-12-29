package com.aethertunnel.vpn;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.pm.ServiceInfo;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import android.net.VpnService;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.system.OsConstants;
import android.util.Log;

import java.io.BufferedReader;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.FileWriter;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.io.PrintWriter;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.TimeUnit;
import java.util.regex.Pattern;

import hev.htproxy.TProxyService;
import mobile.Mobile;

/**
 * Foreground VPN service. It starts the bundled Aether core as a local SOCKS5
 * proxy, carries the VpnService TUN through hev-socks5-tunnel, and reports the
 * status to the Rust UI through {@link Bridge}.
 */
public class AetherVpnService extends VpnService {
    public static final String ACTION_START = "com.aethertunnel.vpn.START";
    public static final String ACTION_STOP = "com.aethertunnel.vpn.STOP";
    private static final String TAG = "AetherVPN";
    private static final int NOTIF_ID = 1;
    private static final String CHANNEL = "aether_vpn";
    private static final int SOCKS_PORT = 1819;
    private static final int MTU = 1380;
    private static final String TUN_IPV4 = "10.0.0.2";
    private static final String TUN_IPV6 = "fc00::2";
    private static final long STARTUP_TIMEOUT_MS = 180_000L;
    private static final Pattern ANSI = Pattern.compile("\u001B\\[[0-9;?]*[ -/]*[@-~]");

    private final Object lock = new Object();
    private volatile boolean stopRequested;
    private volatile boolean running;
    private volatile boolean socksListening;
    private volatile String lastError = "";
    private Thread worker;
    private Process aether;
    private PortRouter portRouter;
    private ParcelFileDescriptor tun;
    private PrintWriter logWriter;
    private volatile boolean firefoxSession;
    private volatile long firefoxConnectedAt;
    private ConnectivityManager.NetworkCallback firefoxNetCallback;
    private volatile boolean firefoxNetworkReportedDown;
    private boolean firefoxNetworkReportedUp;

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String action = intent != null ? intent.getAction() : null;
        if (ACTION_STOP.equals(action)) {
            requestStop();
            return START_NOT_STICKY;
        }
        startForegroundCompat(notification("Connecting…"));
        if (action == null || ACTION_START.equals(action)) {
            synchronized (lock) {
                if (!running) {
                    running = true;
                    stopRequested = false;
                    worker = new Thread(this::runTunnel, "aether-vpn");
                    worker.start();
                }
            }
        }
        return START_STICKY;
    }

    @Override
    public void onTaskRemoved(Intent rootIntent) {
        // Keep the VPN running after the app is closed.
    }

    private void requestStop() {
        stopRequested = true;
        boolean active;
        synchronized (lock) {
            active = running;
        }
        if (active) {
            Bridge.state = Bridge.STATE_DISCONNECTING;
            Bridge.stage = "Disconnecting…";
        } else {
            Bridge.state = Bridge.STATE_DISCONNECTED;
            try {
                stopForeground(STOP_FOREGROUND_REMOVE);
            } catch (Throwable ignored) {
            }
            stopSelf();
        }
    }

    @Override
    public void onRevoke() {
        requestStop();
    }

    @Override
    public void onDestroy() {
        stopRequested = true;
        super.onDestroy();
    }

    private void runTunnel() {
        Bridge.state = Bridge.STATE_CONNECTING;
        Bridge.stage = "Preparing VPN…";
        Bridge.error = "";
        Bridge.downBps = 0;
        Bridge.upBps = 0;
        Bridge.uptime = 0;
        socksListening = false;
        lastError = "";
        try {
            File files = getFilesDir();
            File argsFile = new File(files, "aether-args.txt");
            if (Bridge.isFirefoxMode(this)) {
                runFirefoxTunnel(files);
                return;
            }
            List<String> extra = new ArrayList<>();
            boolean v6 = false;
            if (argsFile.isFile()) {
                for (String line : Files.readAllLines(argsFile.toPath(), StandardCharsets.UTF_8)) {
                    String a = line.trim();
                    if (a.isEmpty()) continue;
                    extra.add(a);
                    if (a.equals("-6") || a.equals("--dual")) v6 = true;
                }
            }

            // Ask for VPN consent if the system has not granted it yet.
            Intent consent = VpnService.prepare(this);
            if (consent != null) {
                Log.i(TAG, "requesting VPN consent");
                Bridge.stage = "Waiting for VPN permission…";
                Bridge.requestVpnConsent();
                long deadline = System.currentTimeMillis() + 90_000L;
                while (true) {
                    if (stopRequested) return;
                    if (System.currentTimeMillis() > deadline) {
                        fail("VPN permission was not granted.");
                        return;
                    }
                    Thread.sleep(300);
                    consent = VpnService.prepare(this);
                    if (consent == null) break;
                }
                Log.i(TAG, "VPN consent granted");
            }
            if (stopRequested) return;

            seedAsset("aether.toml", files, "aether.toml");
            seedAsset("aether-lastconn.toml", files, "aether-lastconn.toml");

            Bridge.stage = "Building the tunnel…";
            Log.i(TAG, "building tun interface");
            Builder builder = new Builder();
            builder.setSession("Aether VPN");
            builder.setMtu(MTU);
            builder.addAddress(TUN_IPV4, 24);
            builder.addRoute("0.0.0.0", 0);
            builder.allowFamily(OsConstants.AF_INET);
            builder.addDnsServer("1.1.1.1");
            builder.addDnsServer("8.8.8.8");
            if (v6) {
                builder.addAddress(TUN_IPV6, 64);
                builder.addRoute("::", 0);
                builder.allowFamily(OsConstants.AF_INET6);
                builder.addDnsServer("2606:4700:4700::1111");
            }
            try {
                builder.addDisallowedApplication(getPackageName());
            } catch (Throwable ignored) {
                // Very old or unusual systems: loopback traffic still works.
            }
            tun = builder.establish();
            if (tun == null) {
                fail("The system refused to create the VPN interface.");
                return;
            }
            Log.i(TAG, "tun established fd=" + tun.getFd());
            if (stopRequested) return;

            File bin = new File(getApplicationInfo().nativeLibraryDir, "libaether.so");
            if (!bin.isFile()) {
                fail("Aether core is missing for " + Build.CPU_ABI + ".");
                return;
            }
            List<String> cmd = new ArrayList<>();
            cmd.add(bin.getAbsolutePath());
            cmd.add("--config");
            cmd.add(new File(files, "aether.toml").getAbsolutePath());
            cmd.add("--perf");
            cmd.add("low");
            cmd.add("--stats");
            cmd.add("--stats-secs");
            cmd.add("1");
            cmd.add("--bind");
            cmd.add("127.0.0.1:" + SOCKS_PORT);
            if (argsFile.isFile()) {
                cmd.addAll(extra);
            } else {
                cmd.add("--wg");
                cmd.add("-4");
                cmd.add("--scan");
                cmd.add("balanced");
                cmd.add("--quick-reconnect");
            }

            Bridge.stage = "Starting Aether…";
            File logFile = new File(files, "aether.log");
            try {
                logWriter = new PrintWriter(new FileWriter(logFile, false), true);
            } catch (Throwable ignored) {
                logWriter = null;
            }
            ProcessBuilder pb = new ProcessBuilder(cmd);
            pb.directory(files);
            pb.redirectErrorStream(true);
            pb.environment().put("HOME", files.getAbsolutePath());
            pb.environment().put("TMPDIR", getCacheDir().getAbsolutePath());
            aether = pb.start();
            Log.i(TAG, "aether started");
            Thread reader = new Thread(() -> readAetherOutput(aether), "aether-log");
            reader.setDaemon(true);
            reader.start();

            long startedAt = System.currentTimeMillis();
            long nextProbe = startedAt + 500L;
            Bridge.stage = "Scanning for a nearby edge…";
            while (true) {
                if (stopRequested) return;
                if (System.currentTimeMillis() - startedAt > STARTUP_TIMEOUT_MS) {
                    fail("Aether did not connect in time. Try another scan mode or protocol.");
                    return;
                }
                if (!aether.isAlive()) {
                    fail(exitError(lastError, false));
                    return;
                }
                long now = System.currentTimeMillis();
                if (socksListening && now >= nextProbe) {
                    Bridge.stage = "Checking the connection…";
                    if (probeSocks()) break;
                    nextProbe = now + 900L;
                } else if (!socksListening && now >= nextProbe) {
                    if (probeSocks()) break;
                    nextProbe = now + 900L;
                }
                Thread.sleep(60);
            }
            if (stopRequested) return;

            Bridge.stage = "Securing your connection…";
            StringBuilder conf = new StringBuilder();
            conf.append("misc:\n  task-stack-size: 86016\n");
            conf.append("tunnel:\n  mtu: ").append(MTU).append('\n');
            conf.append("  ipv4: '").append(TUN_IPV4).append("'\n");
            if (v6) conf.append("  ipv6: '").append(TUN_IPV6).append("'\n");
            conf.append("  icmp: 'off'\n");
            conf.append("socks5:\n  port: ").append(SOCKS_PORT).append('\n');
            conf.append("  address: '127.0.0.1'\n  udp: 'udp'\n  tcp-fastopen: true\n");
            File confFile = new File(files, "hev-socks5-tunnel.yaml");
            try (FileOutputStream out = new FileOutputStream(confFile)) {
                out.write(conf.toString().getBytes(StandardCharsets.UTF_8));
            }
            boolean started;
            try {
                started = TProxyService.TProxyStartService(confFile.getAbsolutePath(), tun.getFd());
            } catch (Throwable t) {
                Log.e(TAG, "hev start failed", t);
                started = false;
            }
            if (!started) {
                fail("Could not start the tunnel engine.");
                return;
            }
            Log.i(TAG, "hev tunnel started");
            if (stopRequested) return;
            Bridge.state = Bridge.STATE_CONNECTED;
            Bridge.stage = "";
            showNotification("Connected");

            while (!stopRequested) {
                if (!aether.isAlive()) {
                    fail(exitError(lastError, true));
                    return;
                }
                Thread.sleep(200);
            }
        } catch (Throwable t) {
            if (!stopRequested) {
                Log.e(TAG, "tunnel failed", t);
                fail("Something went wrong: " + t.getMessage());
            }
        } finally {
            finish();
        }
    }

    /** Firefox mode: the Go core in core.aar connects to Mozilla; the VPN TUN
     *  reaches the core's tun2socks listener through hev-socks5-tunnel. */
    private void runFirefoxTunnel(File files) throws Exception {
        firefoxSession = true;
        firefoxConnectedAt = 0;
        Bridge.stage = "Preparing Firefox VPN…";

        // Ask for VPN consent if the system has not granted it yet.
        Intent consent = VpnService.prepare(this);
        if (consent != null) {
            Log.i(TAG, "requesting VPN consent");
            Bridge.stage = "Waiting for VPN permission…";
            Bridge.requestVpnConsent();
            long deadline = System.currentTimeMillis() + 90_000L;
            while (true) {
                if (stopRequested) return;
                if (System.currentTimeMillis() > deadline) {
                    fail("VPN permission was not granted.");
                    return;
                }
                Thread.sleep(300);
                consent = VpnService.prepare(this);
                if (consent == null) break;
            }
            Log.i(TAG, "VPN consent granted");
        }
        if (stopRequested) return;

        String startError = FirefoxCore.start(this, false);
        if (!startError.isEmpty()) {
            fail("Firefox engine: " + truncate(startError, 120));
            return;
        }
        if (!Mobile.running()) {
            fail("The Firefox engine did not start.");
            return;
        }

        Bridge.stage = "Connecting to Firefox VPN…";
        watchFirefoxNetwork();
        Mobile.connect();
        long startedAt = System.currentTimeMillis();
        while (true) {
            if (stopRequested) return;
            if (!Mobile.running()) {
                fail("The Firefox engine stopped unexpectedly.");
                return;
            }
            if (!Mobile.isOn()) {
                // The UI reads the detailed failure code from the core's
                // dashboard API when it sees this marker.
                fail("__firefox_status__");
                return;
            }
            if (!Mobile.connectPending()) {
                String country = Mobile.exitCountry();
                if (country != null && country.length() == 2) break;
            }
            if (System.currentTimeMillis() - startedAt > 200_000L) {
                fail("Firefox VPN did not connect in time. Try another server or transport.");
                return;
            }
            Thread.sleep(120);
        }
        if (stopRequested) return;

        Bridge.stage = "Building the tunnel…";
        int mtu = Mobile.tunMTU();
        if (mtu <= 0) mtu = 1500;
        String tunnelConfig = Mobile.tunConfig(mtu);
        // hev-socks5-tunnel has one upstream only. Point it at the local port
        // router so web ports ride Mozilla and every other port (games, voice
        // chat) goes direct: WARP is blocked or unstable where Firefox mode
        // is needed, so tunnelling those ports through it dropped sessions.
        String hevConfig = tunnelConfig;
        try {
            String yaml = new String(Files.readAllBytes(new File(tunnelConfig).toPath()),
                    StandardCharsets.UTF_8);
            TunInfo info = parseTunConfig(yaml);
            if (info != null && info.corePort > 0) {
                PortRouter router = new PortRouter(info.corePort, info.username, info.password);
                router.start();
                String rewritten = rewriteTunConfig(yaml, router.port());
                if (rewritten != null) {
                    try {
                        File routerConf = new File(files, "firefox-router.yaml");
                        try (FileOutputStream out = new FileOutputStream(routerConf)) {
                            out.write(rewritten.getBytes(StandardCharsets.UTF_8));
                        }
                        portRouter = router;
                        hevConfig = routerConf.getAbsolutePath();
                    } catch (IOException e) {
                        router.stop();
                        Log.w(TAG, "firefox router config could not be written", e);
                    }
                } else {
                    router.stop();
                    Log.w(TAG, "firefox tun config not recognised; keeping core upstream");
                }
            }
        } catch (Throwable t) {
            Log.w(TAG, "port router not started", t);
        }

        Builder builder = new Builder();
        builder.setSession("Aether VPN");
        builder.setMtu(mtu);
        builder.addAddress("172.19.0.1", 30);
        builder.addRoute("0.0.0.0", 0);
        builder.allowFamily(OsConstants.AF_INET);
        builder.addDnsServer("172.19.0.2");
        builder.addAddress("fdfe:dcba:9876::1", 126);
        builder.addRoute("::", 0);
        builder.allowFamily(OsConstants.AF_INET6);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) builder.setMetered(false);
        try {
            builder.addDisallowedApplication(getPackageName());
        } catch (Throwable ignored) {
            // Very old or unusual systems: loopback traffic still works.
        }
        // Games leave the VPN: see addGameBypass.
        addGameBypass(builder);
        tun = builder.establish();
        if (tun == null) {
            fail("The system refused to create the VPN interface.");
            return;
        }
        Log.i(TAG, "firefox tun established fd=" + tun.getFd());
        if (stopRequested) return;

        boolean started;
        try {
            started = TProxyService.TProxyStartService(hevConfig, tun.getFd());
        } catch (Throwable t) {
            Log.e(TAG, "hev start failed", t);
            started = false;
        }
        if (!started) {
            fail("Could not start the tunnel engine.");
            return;
        }
        Log.i(TAG, "firefox hev tunnel started");
        if (stopRequested) return;

        Bridge.state = Bridge.STATE_CONNECTED;
        Bridge.stage = "";
        Bridge.error = "";
        firefoxConnectedAt = System.currentTimeMillis();
        showNotification("Connected");

        while (!stopRequested) {
            if (!Mobile.running()) {
                fail("The Firefox engine stopped unexpectedly.");
                return;
            }
            if (!Mobile.isOn()) {
                fail("__firefox_status__");
                return;
            }
            updateFirefoxSpeed();
            Bridge.uptime = Math.max(0L, (System.currentTimeMillis() - firefoxConnectedAt) / 1000L);
            Thread.sleep(200);
        }
    }

    /** The socks5 listener details from the core's hev-socks5-tunnel config. */
    private static final class TunInfo {
        int corePort;
        String username = "";
        String password = "";
    }

    /** Native libraries that only games ship. */
    private static final String[] GAME_LIBS = {
        "libunity.so", "libil2cpp.so", "libmono", "libue3.so", "libue4.so", "libue5.so",
        "libunreal.so", "libcocos", "libgodot", "libyoyo.so", "libgdx.so", "libroblox",
        "libminecraftpe.so", "libg.so", "libfmod", "libwwise.so", "libtersafe", "libtsssdk",
        "libanogs"
    };

    /** Package-name tokens of game studios and of common game titles. */
    private static final String[] GAME_PACKAGES = {
        "wargaming", "lesta", "supercell", "mojang", "roblox", "pubg", "garena", "moonton",
        "activision", "gameloft", "miniclip", "outfit7", "innersloth", "epicgames", "mihoyo",
        "hoyoverse", "krafton", "niantic", "rovio", "playrix", "zynga", "scopely", "king.com",
        "voodoo", "saygames", "rivergame", "dreamgames", "levelinfinite", "ea.games",
        "8ballpool", "subwaysurf", "amongus", "freefire", "fortnite", "minecraft",
        "mobilelegends", "callofduty", "clashofclans", "clashroyale", "brawlstars",
        "wotblitz", "ludo"
    };

    /**
     * Lets game apps leave the VPN in Firefox mode.
     *
     * <p>Mozilla's proxy carries only web ports, so a game's traffic splits in
     * two: its HTTPS calls ride Mozilla's exit while its game ports go direct
     * from the phone, and its DNS answers are the tunnel's fake addresses
     * (198.18.0.0/15). Games use both legs with the same session and check the
     * address they got, so they stall at "connecting". An app the VPN does not
     * carry behaves exactly as it does with the VPN off: one exit address,
     * real DNS, every port and protocol. Games connect as usual while every
     * other app keeps using Firefox mode.
     *
     * <p>A game is recognised by its declared category (Android 8+), by a
     * game-only native library (Unity, Unreal, Cocos, Godot, Roblox, ...), or
     * by its package name (game studios and well-known titles).
     */
    private void addGameBypass(Builder builder) {
        List<ApplicationInfo> apps;
        try {
            PackageManager pm = getPackageManager();
            apps = pm.getInstalledApplications(0);
        } catch (Throwable t) {
            Log.w(TAG, "game bypass: could not list apps", t);
            return;
        }
        String self = getPackageName();
        StringBuilder names = new StringBuilder();
        int count = 0;
        for (ApplicationInfo app : apps) {
            if (app == null || app.packageName == null) continue;
            if (self.equals(app.packageName)) continue;
            if (!looksLikeGame(app)) continue;
            try {
                builder.addDisallowedApplication(app.packageName);
                if (count == 0) {
                    names.append(app.packageName);
                } else if (names.length() < 400) {
                    names.append(", ").append(app.packageName);
                }
                count++;
            } catch (Throwable ignored) {
                // Package went away between listing and adding.
            }
        }
        Log.i(TAG, "games bypass the VPN: " + count + (count > 0 ? " (" + names + ")" : ""));
    }

    private boolean looksLikeGame(ApplicationInfo app) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
                && app.category == ApplicationInfo.CATEGORY_GAME) {
            return true;
        }
        String pkg = app.packageName == null ? "" : app.packageName.toLowerCase(Locale.US);
        for (String token : GAME_PACKAGES) {
            if (pkg.contains(token)) return true;
        }
        String dir = app.nativeLibraryDir;
        if (dir == null) return false;
        File[] libs;
        try {
            libs = new File(dir).listFiles();
        } catch (Throwable t) {
            libs = null;
        }
        if (libs == null) return false;
        for (File lib : libs) {
            String name = lib.getName();
            for (String token : GAME_LIBS) {
                if (name.equals(token) || name.startsWith(token)) return true;
            }
        }
        return false;
    }

    private static TunInfo parseTunConfig(String yaml) {
        TunInfo info = new TunInfo();
        boolean inSocks = false;
        for (String line : yaml.split("\n", -1)) {
            String trimmed = line.trim();
            if (trimmed.isEmpty() || trimmed.startsWith("#")) continue;
            boolean indented = line.charAt(0) == ' ' || line.charAt(0) == '\t';
            if (!indented) {
                inSocks = trimmed.equals("socks5:");
                continue;
            }
            if (!inSocks) continue;
            int colon = trimmed.indexOf(':');
            if (colon <= 0) continue;
            String key = trimmed.substring(0, colon).trim();
            String value = unquote(trimmed.substring(colon + 1));
            if (key.equals("port")) {
                try {
                    info.corePort = Integer.parseInt(value);
                } catch (NumberFormatException ignored) {
                }
            } else if (key.equals("username")) {
                info.username = value;
            } else if (key.equals("password")) {
                info.password = value;
            }
        }
        return info.corePort > 0 ? info : null;
    }

    /** Rewrites the core's hev config so hev dials the local port router. */
    private static String rewriteTunConfig(String yaml, int routerPort) {
        StringBuilder out = new StringBuilder();
        boolean inSocks = false;
        boolean portSet = false;
        for (String line : yaml.split("\n", -1)) {
            String trimmed = line.trim();
            boolean indented = !line.isEmpty() && (line.charAt(0) == ' ' || line.charAt(0) == '\t');
            if (!trimmed.isEmpty() && !indented && !trimmed.startsWith("#")) {
                inSocks = trimmed.equals("socks5:");
            }
            if (inSocks && indented) {
                int colon = trimmed.indexOf(':');
                String key = colon > 0 ? trimmed.substring(0, colon).trim() : "";
                if (key.equals("port")) {
                    int cut = line.indexOf("port");
                    out.append(line, 0, Math.max(cut, 0)).append("port: ").append(routerPort).append('\n');
                    portSet = true;
                    continue;
                }
                if (key.equals("username") || key.equals("password")) {
                    continue;
                }
            }
            out.append(line).append('\n');
        }
        return portSet ? out.toString() : null;
    }

    private static String unquote(String value) {
        String v = value.trim();
        if (v.length() >= 2) {
            char first = v.charAt(0);
            char last = v.charAt(v.length() - 1);
            if ((first == '\'' && last == '\'') || (first == '"' && last == '"')) {
                v = v.substring(1, v.length() - 1);
            }
        }
        return v;
    }

    private void updateFirefoxSpeed() {
        try {
            String speed = Mobile.speed();
            if (speed == null) return;
            String[] parts = speed.split(",");
            if (parts.length >= 2) {
                Bridge.downBps = parseLong(parts[0]);
                Bridge.upBps = parseLong(parts[1]);
            }
        } catch (Throwable ignored) {
        }
    }

    private static double parseLong(String text) {
        try {
            return Double.parseDouble(text.trim());
        } catch (Throwable t) {
            return 0.0;
        }
    }

    /** Tells the core when the phone's underlying network changes. */
    /**
     * Tells the core about the phone's network (lost, or back / another one)
     * and makes the VPN follow the best non-VPN network as its underlying
     * network. On Android 12+ the default network can be this VPN itself, so
     * the callback is registered for the best matching non-VPN network.
     */
    private void watchFirefoxNetwork() {
        if (firefoxNetCallback != null) return;
        try {
            ConnectivityManager cm = getSystemService(ConnectivityManager.class);
            if (cm == null) return;
            ConnectivityManager.NetworkCallback callback = new ConnectivityManager.NetworkCallback() {
                private Network current;
                private boolean lost;

                @Override
                public void onAvailable(Network network) {
                    try {
                        NetworkCapabilities caps = cm.getNetworkCapabilities(network);
                        if (caps != null && caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) return;
                        boolean switched = (current != null && !current.equals(network))
                                || (current == null && lost);
                        current = network;
                        lost = false;
                        setUnderlyingNetworks(new Network[]{network});
                        if (switched || !firefoxNetworkReportedUp) {
                            reportFirefoxNetwork(true, switched);
                        }
                    } catch (Throwable ignored) {
                    }
                }

                @Override
                public void onLost(Network network) {
                    if (current != null && !current.equals(network)) return;
                    current = null;
                    lost = true;
                    try {
                        setUnderlyingNetworks(null);
                    } catch (Throwable ignored) {
                    }
                    reportFirefoxNetwork(false, false);
                }
            };
            if (Build.VERSION.SDK_INT >= 31) {
                NetworkRequest request = new NetworkRequest.Builder()
                        .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                        .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
                        .build();
                cm.registerBestMatchingNetworkCallback(
                        request, callback, new Handler(Looper.getMainLooper()));
            } else {
                cm.registerDefaultNetworkCallback(callback);
            }
            firefoxNetCallback = callback;
            firefoxNetworkReportedDown = false;
            firefoxNetworkReportedUp = false;
            boolean hasNetwork = false;
            try {
                for (Network n : cm.getAllNetworks()) {
                    NetworkCapabilities caps = cm.getNetworkCapabilities(n);
                    if (caps != null
                            && caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                            && !caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) {
                        hasNetwork = true;
                        break;
                    }
                }
            } catch (Throwable ignored) {
            }
            // Android 10+ hides the default route from apps (/proc/net/route
            // has no default route on mobile data), so the core cannot detect
            // the phone's network on its own: report the current state now
            // instead of waiting for a change that may never come.
            reportFirefoxNetwork(hasNetwork, false);
        } catch (Throwable t) {
            Log.w(TAG, "firefox network watch failed", t);
        }
    }

    /** Tells the core about the phone's network state, skipping repeats. */
    private synchronized void reportFirefoxNetwork(boolean up, boolean changedNetwork) {
        if (up) {
            if (firefoxNetworkReportedUp && !changedNetwork) return;
            firefoxNetworkReportedUp = true;
            firefoxNetworkReportedDown = false;
        } else {
            if (firefoxNetworkReportedDown) return;
            firefoxNetworkReportedDown = true;
            firefoxNetworkReportedUp = false;
        }
        if (Mobile.running()) Mobile.networkChanged(up);
    }

    private void stopFirefoxNetwork() {
        ConnectivityManager.NetworkCallback callback = firefoxNetCallback;
        firefoxNetCallback = null;
        firefoxNetworkReportedDown = false;
        firefoxNetworkReportedUp = false;
        if (callback == null) return;
        try {
            getSystemService(ConnectivityManager.class).unregisterNetworkCallback(callback);
        } catch (Throwable ignored) {
        }
    }

    private void finish() {
        stopFirefoxNetwork();
        try {
            TProxyService.TProxyStopService();
        } catch (Throwable ignored) {
        }
        PortRouter router = portRouter;
        portRouter = null;
        if (router != null) {
            try {
                router.stop();
            } catch (Throwable ignored) {
            }
        }
        if (firefoxSession) {
            firefoxSession = false;
            FirefoxCore.disconnectTunnel();
        }
        ParcelFileDescriptor fd = tun;
        tun = null;
        if (fd != null) {
            try {
                fd.close();
            } catch (Throwable ignored) {
            }
        }
        Process p = aether;
        aether = null;
        if (p != null) {
            p.destroy();
            try {
                if (!p.waitFor(2, TimeUnit.SECONDS)) p.destroyForcibly();
            } catch (Throwable t) {
                p.destroyForcibly();
            }
        }
        if (logWriter != null) {
            logWriter.close();
            logWriter = null;
        }
        Bridge.downBps = 0;
        Bridge.upBps = 0;
        Bridge.uptime = 0;
        Bridge.stage = "";
        Bridge.state = Bridge.STATE_DISCONNECTED;
        synchronized (lock) {
            running = false;
            worker = null;
        }
        try {
            stopForeground(STOP_FOREGROUND_REMOVE);
        } catch (Throwable ignored) {
        }
        stopSelf();
        if (!Bridge.uiActive) {
            // The UI is not visible; reset the process so the next launch
            // starts cleanly instead of crashing on a stale GL surface.
            new Thread(() -> {
                try {
                    Thread.sleep(300);
                } catch (InterruptedException ignored) {
                }
                System.exit(0);
            }, "aether-exit").start();
        }
    }

    private void fail(String message) {
        Bridge.error = truncate(message, 150);
        Log.i(TAG, "failed: " + Bridge.error);
    }

    private void seedAsset(String asset, File dir, String name) {
        File target = new File(dir, name);
        if (target.exists() && target.length() > 0) return;
        try (InputStream in = getAssets().open(asset);
             FileOutputStream out = new FileOutputStream(target)) {
            byte[] buf = new byte[8192];
            int n;
            while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
        } catch (IOException ignored) {
            // Optional seed asset; the core provisions its own identity on
            // first connect when no seed config is bundled.
        }
    }

    private synchronized void writeLog(String line) {
        if (logWriter != null) logWriter.println(line);
    }

    private void readAetherOutput(Process process) {
        if (process == null) return;
        double lastUp = -1;
        double lastDown = -1;
        long lastAt = 0;
        try (BufferedReader br = new BufferedReader(
                new InputStreamReader(process.getInputStream(), StandardCharsets.UTF_8))) {
            String raw;
            while ((raw = br.readLine()) != null) {
                if (stopRequested) break;
                String clean = ANSI.matcher(raw).replaceAll("").trim();
                if (clean.isEmpty()) continue;
                writeLog(clean);
                String lower = clean.toLowerCase(Locale.ROOT);
                if (lineIsProblem(lower)) lastError = truncate(cleanLogMessage(clean), 150);
                String stage = stageFor(lower);
                if (stage != null && Bridge.state == Bridge.STATE_CONNECTING) Bridge.stage = stage;
                if (lower.contains("socks5 server listening") || lower.contains("serving socks5")) {
                    socksListening = true;
                }
                double[] st = parseStats(clean);
                if (st != null) {
                    long now = System.nanoTime();
                    double up = st[0];
                    double down = st[1];
                    double downBps = 0;
                    double upBps = 0;
                    if (lastAt != 0) {
                        double dt = (now - lastAt) / 1_000_000_000.0;
                        if (dt > 0.2 && down >= lastDown && up >= lastUp) {
                            downBps = (down - lastDown) / dt;
                            upBps = (up - lastUp) / dt;
                        }
                    }
                    lastUp = up;
                    lastDown = down;
                    lastAt = now;
                    Bridge.downBps = downBps;
                    Bridge.upBps = upBps;
                    Bridge.uptime = (long) st[2];
                }
            }
        } catch (Throwable t) {
            if (!stopRequested) Log.w(TAG, "reader stopped: " + t);
        }
    }

    private static boolean lineIsProblem(String lower) {
        String[] needles = {
                "error", "fail", "no endpoint", "deadline reached", "refused", "panic", "timed out"
        };
        for (String n : needles) {
            if (lower.contains(n)) return true;
        }
        return false;
    }

    private static String stageFor(String lower) {
        if (lower.contains("hunting for a") || lower.contains("scan mode=")) {
            return "Scanning for a nearby edge…";
        }
        if (lower.contains("verifying cached")) return "Checking the saved edge…";
        if (lower.contains("using cloudflare edge")
                || (lower.contains("cached endpoint") && lower.contains("still works"))) {
            return "Edge found. Building the tunnel…";
        }
        if (lower.contains("validating")) return "Building the secure tunnel…";
        if (lower.contains("serving socks5") || lower.contains("socks5 server listening")) {
            return "Checking the connection…";
        }
        if (lower.contains("reconnecting")) return "Reconnecting…";
        return null;
    }

    private static String cleanLogMessage(String line) {
        String text = line.trim();
        int pos = text.indexOf("] ");
        if (pos >= 0) {
            String rest = text.substring(pos + 2).trim();
            if (!rest.isEmpty()) return rest;
        }
        return text;
    }

    private static String exitError(String lastError, boolean ready) {
        if (lastError != null && !lastError.isEmpty()) return truncate(lastError, 150);
        if (ready) return "Connection lost. Aether stopped unexpectedly.";
        return "Aether stopped before connecting.";
    }

    private static String truncate(String text, int max) {
        if (text == null) return "";
        if (text.length() <= max) return text;
        return text.substring(0, max).trim() + "…";
    }

    /** Parse `[=] up 1.4 KiB down 2.9 MiB uptime 00:00:41` into {up, down, seconds}. */
    private static double[] parseStats(String line) {
        int i = line.indexOf("[=] up ");
        if (i < 0) return null;
        String rest = line.substring(i + 7);
        int d = rest.indexOf(" down ");
        if (d < 0) return null;
        String upText = rest.substring(0, d);
        String rest2 = rest.substring(d + 6);
        int u = rest2.indexOf(" uptime ");
        if (u < 0) return null;
        String downText = rest2.substring(0, u);
        String uptimeText = rest2.substring(u + 8).trim();
        int sp = uptimeText.indexOf(' ');
        if (sp > 0) uptimeText = uptimeText.substring(0, sp);
        Double up = parseSize(upText);
        Double down = parseSize(downText);
        if (up == null || down == null) return null;
        long secs = parseUptime(uptimeText);
        if (secs < 0) return null;
        return new double[]{up, down, (double) secs};
    }

    private static Double parseSize(String text) {
        String[] parts = text.trim().split("\\s+");
        if (parts.length < 2) return null;
        double value;
        try {
            value = Double.parseDouble(parts[0]);
        } catch (NumberFormatException e) {
            return null;
        }
        switch (parts[1]) {
            case "B":
                return value;
            case "KiB":
            case "KB":
                return value * 1024.0;
            case "MiB":
            case "MB":
                return value * 1024.0 * 1024.0;
            case "GiB":
            case "GB":
                return value * 1024.0 * 1024.0 * 1024.0;
            case "TiB":
            case "TB":
                return value * 1024.0 * 1024.0 * 1024.0 * 1024.0;
            default:
                return null;
        }
    }

    private static long parseUptime(String text) {
        String[] parts = text.trim().split(":");
        if (parts.length < 3) return -1;
        try {
            long h = Long.parseLong(parts[0]);
            long m = Long.parseLong(parts[1]);
            long s = Long.parseLong(parts[2]);
            return h * 3600 + m * 60 + s;
        } catch (NumberFormatException e) {
            return -1;
        }
    }

    private static byte[] readN(InputStream in, int n) throws Exception {
        byte[] buf = new byte[n];
        int off = 0;
        while (off < n) {
            int r = in.read(buf, off, n - off);
            if (r < 0) throw new java.io.EOFException();
            off += r;
        }
        return buf;
    }

    /** Confirm the local SOCKS5 hop carries a real HTTP request. */
    private boolean probeSocks() {
        try (Socket s = new Socket()) {
            s.connect(new InetSocketAddress("127.0.0.1", SOCKS_PORT), 700);
            s.setSoTimeout(4000);
            OutputStream out = s.getOutputStream();
            InputStream in = s.getInputStream();
            out.write(new byte[]{0x05, 0x01, 0x00});
            out.flush();
            byte[] g = readN(in, 2);
            if (g[0] != 0x05 || g[1] != 0x00) return false;
            byte[] host = "www.gstatic.com".getBytes(StandardCharsets.US_ASCII);
            ByteArrayOutputStream req = new ByteArrayOutputStream();
            req.write(0x05);
            req.write(0x01);
            req.write(0x00);
            req.write(0x03);
            req.write(host.length);
            req.write(host);
            req.write(0x00);
            req.write(80);
            out.write(req.toByteArray());
            out.flush();
            byte[] head = readN(in, 4);
            if (head[0] != 0x05 || head[1] != 0x00) return false;
            switch (head[3]) {
                case 0x01:
                    readN(in, 6);
                    break;
                case 0x03: {
                    int len = readN(in, 1)[0] & 0xff;
                    readN(in, len + 2);
                    break;
                }
                case 0x04:
                    readN(in, 18);
                    break;
                default:
                    return false;
            }
            String get = "GET /generate_204 HTTP/1.1\r\nHost: www.gstatic.com\r\n"
                    + "User-Agent: AetherVPN\r\nAccept: */*\r\nConnection: close\r\n\r\n";
            out.write(get.getBytes(StandardCharsets.US_ASCII));
            out.flush();
            byte[] buf = new byte[160];
            int n = in.read(buf);
            if (n <= 0) return false;
            String text = new String(buf, 0, n, StandardCharsets.ISO_8859_1);
            int eol = text.indexOf('\n');
            String status = (eol > 0 ? text.substring(0, eol) : text).trim();
            return status.startsWith("HTTP/1.") && (status.contains(" 204") || status.contains(" 200"));
        } catch (Throwable t) {
            return false;
        }
    }

    private Notification notification(String text) {
        NotificationManager nm = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
        if (Build.VERSION.SDK_INT >= 26 && nm != null) {
            NotificationChannel ch = new NotificationChannel(
                    CHANNEL, "VPN status", NotificationManager.IMPORTANCE_LOW);
            ch.setShowBadge(false);
            nm.createNotificationChannel(ch);
        }
        Intent open = getPackageManager().getLaunchIntentForPackage(getPackageName());
        if (open == null) open = new Intent(this, MainActivity.class);
        // Ask the system to play the full splash screen (with icon) when the
        // app is opened from the notification; without this, Android 12+ shows
        // a blank background and the launch animation looks broken.
        Bundle openOptions = new Bundle();
        openOptions.putInt("android.activity.splashScreenStyle", 1);
        PendingIntent openPi = PendingIntent.getActivity(this, 0, open,
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE,
                openOptions);
        Intent stopIntent = new Intent(this, AetherVpnService.class).setAction(ACTION_STOP);
        PendingIntent stopPi = PendingIntent.getService(this, 1, stopIntent,
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        Notification.Builder b = Build.VERSION.SDK_INT >= 26
                ? new Notification.Builder(this, CHANNEL)
                : new Notification.Builder(this);
        b.setSmallIcon(android.R.drawable.ic_lock_lock)
                .setContentTitle("Aether VPN")
                .setContentText(text)
                .setContentIntent(openPi)
                .setOngoing(true)
                .addAction(new Notification.Action.Builder(android.R.drawable.ic_menu_close_clear_cancel, "Disconnect", stopPi).build());
        return b.build();
    }

    private void showNotification(String text) {
        try {
            NotificationManager nm = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
            if (nm != null) nm.notify(NOTIF_ID, notification(text));
        } catch (Throwable ignored) {
        }
    }

    private void startForegroundCompat(Notification n) {
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(NOTIF_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE);
        } else {
            startForeground(NOTIF_ID, n);
        }
    }
}
