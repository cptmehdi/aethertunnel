package com.aethertunnel.vpn;

import android.content.Context;
import android.util.Log;

import java.io.File;
import java.util.TimeZone;

import mobile.Mobile;

/** Runs Arman VPN's Go core in this process (gomobile library in core.aar). */
final class FirefoxCore {
    private static final String TAG = "AetherVPN";
    private static final String DIR = "firefox";

    private FirefoxCore() {}

    /** The Firefox engine's own data folder: accounts, config, token and logs. */
    static File dataDir(Context context) {
        File dir = new File(context.getFilesDir(), DIR);
        if (!dir.exists()) dir.mkdirs();
        return dir;
    }

    private static File warpEngine(Context context) {
        return new File(context.getApplicationInfo().nativeLibraryDir, "libaether.so");
    }

    static boolean warpAvailable(Context context) {
        return warpEngine(context).isFile();
    }

    /** Starts the Go core (proxy on or off) if it is not already running. */
    static synchronized String start(Context context, boolean on) {
        try {
            if (!Mobile.running()) {
                TimeZone zone = TimeZone.getDefault();
                Mobile.setTimeZone(zone.getID(), zone.getOffset(System.currentTimeMillis()) / 1000);
                File warp = warpEngine(context);
                if (warp.isFile()) Mobile.setWarpEngine(warp.getAbsolutePath());
                Mobile.start(dataDir(context).getAbsolutePath(), on);
            }
            return "";
        } catch (Throwable t) {
            Log.e(TAG, "firefox core did not start", t);
            String message = t.getMessage();
            return message == null || message.isEmpty() ? t.getClass().getSimpleName() : message;
        }
    }

    static synchronized void stop() {
        try {
            if (Mobile.running()) Mobile.stop();
        } catch (Throwable t) {
            Log.w(TAG, "firefox core stop failed", t);
        }
    }

    /** The private dashboard API port, or 0 while the core is not ready. */
    static int apiPort() {
        try {
            String address = Mobile.dashboardAddress();
            if (address == null) return 0;
            int colon = address.lastIndexOf(':');
            if (colon < 0) return 0;
            int port = Integer.parseInt(address.substring(colon + 1).trim());
            return port > 0 && port <= 65535 ? port : 0;
        } catch (Throwable t) {
            return 0;
        }
    }

    /** Releases the tunnel listener and turns the proxy off; the API stays up. */
    static void disconnectTunnel() {
        try {
            Mobile.stopTun();
        } catch (Throwable ignored) {
        }
        try {
            if (Mobile.running()) Mobile.setOn(false);
        } catch (Throwable ignored) {
        }
    }
}
