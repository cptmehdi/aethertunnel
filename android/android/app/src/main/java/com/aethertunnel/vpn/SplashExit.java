package com.aethertunnel.vpn;

import android.app.Activity;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;
import android.view.View;
import android.view.ViewGroup;
import android.window.SplashScreenView;

/**
 * Android 12+ system splash hand-over. The splash is dismissed as soon as the
 * native UI has its first frames on screen; the launch cover below shows the
 * identical background and badge, so the hand-over is invisible.
 *
 * On Android 13+ the framework transfers its splash view into the app window
 * and waits for that view to be drawn before it removes the starting window.
 * NativeActivity renders straight to the window surface with OpenGL and never
 * draws its view hierarchy, so the pending on-draw callback is dispatched
 * explicitly. Otherwise the system waits out its 2 second transfer timeout,
 * which makes the app feel very slow to open.
 */
final class SplashExit {
    private static final long POKE_INTERVAL_MS = 16L;
    private static final long POKE_TIMEOUT_MS = 900L;

    private static final Handler main = new Handler(Looper.getMainLooper());
    private static SplashScreenView pendingView;
    private static View decor;
    private static long pokeStart = 0L;
    private static boolean poking = false;

    private SplashExit() {}

    static void install(Activity activity) {
        if (Build.VERSION.SDK_INT < 31) return;
        try {
            activity.getSplashScreen().setOnExitAnimationListener(SplashExit::play);
            Bridge.splashActive = true;
            try {
                decor = activity.getWindow().peekDecorView();
            } catch (Throwable ignored) {
            }
            if (decor == null) {
                try {
                    decor = activity.getWindow().getDecorView();
                } catch (Throwable ignored) {
                }
            }
        } catch (Throwable t) {
            Bridge.splashActive = false;
            Log.w("AetherVPN", "splash hook failed", t);
        }
    }

    /** Called by the framework once the splash view belongs to the app. */
    private static void play(SplashScreenView view) {
        stopPoke();
        pendingView = null;
        // The framework hides its starting window now; the launch cover with
        // the identical background and badge takes over seamlessly.
        Bridge.splashActive = false;
        try {
            view.remove();
        } catch (Throwable ignored) {
        }
    }

    /** Called from the native UI once its first frames have been presented. */
    static void nativeReady() {
        if (pendingView != null) return;
        if (Build.VERSION.SDK_INT >= 33) startPoke();
    }

    static void dismiss() {
        stopPoke();
        pendingView = null;
        Bridge.splashActive = false;
    }

    private static void startPoke() {
        if (poking) return;
        poking = true;
        pokeStart = SystemClock.uptimeMillis();
        main.post(pokeRunnable);
    }

    private static void stopPoke() {
        poking = false;
        main.removeCallbacks(pokeRunnable);
    }

    private static final Runnable pokeRunnable = new Runnable() {
        @Override
        public void run() {
            if (!poking) return;
            if (SystemClock.uptimeMillis() - pokeStart > POKE_TIMEOUT_MS) {
                poking = false;
                return;
            }
            View d = decor;
            if (d != null) {
                try {
                    if (hasSplashView(d)) {
                        // Triggers the framework's pending on-draw listener,
                        // which completes the splash transfer immediately.
                        d.getViewTreeObserver().dispatchOnDraw();
                    }
                } catch (Throwable t) {
                    Log.w("AetherVPN", "splash transfer nudge failed", t);
                    poking = false;
                    return;
                }
            }
            main.postDelayed(this, POKE_INTERVAL_MS);
        }
    };

    private static boolean hasSplashView(View view) {
        if (view instanceof SplashScreenView) return true;
        if (view instanceof ViewGroup) {
            ViewGroup group = (ViewGroup) view;
            for (int i = 0; i < group.getChildCount(); i++) {
                if (hasSplashView(group.getChildAt(i))) return true;
            }
        }
        return false;
    }
}
