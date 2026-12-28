package com.aethertunnel.vpn;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.res.Configuration;
import android.net.VpnService;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.Rect;
import android.graphics.drawable.ColorDrawable;
import android.os.Build;
import android.provider.Settings;
import android.util.DisplayMetrics;
import android.util.Log;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.WindowMetrics;
import android.view.inputmethod.InputMethodManager;

import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;

import org.json.JSONObject;

/** Small static bridge between the Rust UI and Android. */
public final class Bridge {
    public static final int STATE_DISCONNECTED = 0;
    public static final int STATE_CONNECTING = 1;
    public static final int STATE_CONNECTED = 2;
    public static final int STATE_DISCONNECTING = 3;

    public static volatile int state = STATE_DISCONNECTED;
    public static volatile String stage = "";
    public static volatile String error = "";
    public static volatile double downBps = 0;
    public static volatile double upBps = 0;
    public static volatile long uptime = 0;

    private static volatile int[] cachedInsets = new int[]{0, 0, 0, 0};
    private static volatile int cachedIme = 0;
    private static volatile int[] cachedSize = new int[]{0, 0};
    private static volatile float cachedDensity = 1f;
    private static volatile boolean askedNotifications = false;
    private static volatile Activity mainActivity;
    public static volatile boolean uiActive = false;
    /** True from MainActivity.onCreate until the Android 12+ splash exits. */
    public static volatile boolean splashActive = false;

    static final int WINDOW_BG_DARK = 0xFF10121A;
    static final int WINDOW_BG_LIGHT = 0xFFEEF1F8;
    static final int WINDOW_BG_DARK_FIREFOX = 0xFF1C1B22;
    static final int WINDOW_BG_LIGHT_FIREFOX = 0xFFF4F4F7;

    private Bridge() {}

    /**
     * Runs in MainActivity.onCreate before the native UI starts. It paints the
     * window behind the first frame with the saved app appearance and stores
     * fresh screen metrics, so the opening frame has the right colours and
     * scale before the splash screen goes away.
     */
    public static void init(Activity a) {
        mainActivity = a;
        cachedInsets = new int[]{0, 0, 0, 0};
        cachedIme = 0;
        splashActive = false;
        try {
            cachedDensity = a.getResources().getDisplayMetrics().density;
        } catch (Throwable ignored) {
        }
        try {
            boolean dark = isAppDark(a);
            boolean firefox = isAppFirefox(a);
            int background = firefox
                    ? (dark ? WINDOW_BG_DARK_FIREFOX : WINDOW_BG_LIGHT_FIREFOX)
                    : (dark ? WINDOW_BG_DARK : WINDOW_BG_LIGHT);
            Window w = a.getWindow();
            w.setBackgroundDrawable(new ColorDrawable(background));
        } catch (Throwable t) {
            Log.w("AetherVPN", "launch background failed", t);
        }
        try {
            if (Build.VERSION.SDK_INT >= 30) {
                WindowMetrics wm = a.getWindowManager().getCurrentWindowMetrics();
                Rect bounds = wm.getBounds();
                cachedSize = new int[]{bounds.width(), bounds.height()};
                Insets i = wm.getWindowInsets().getInsetsIgnoringVisibility(
                        WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
                cachedInsets = new int[]{i.left, i.top, i.right, i.bottom};
            } else {
                DisplayMetrics dm = new DisplayMetrics();
                a.getWindowManager().getDefaultDisplay().getRealMetrics(dm);
                cachedSize = new int[]{dm.widthPixels, dm.heightPixels};
            }
        } catch (Throwable t) {
            Log.w("AetherVPN", "launch metrics failed", t);
            try {
                DisplayMetrics dm = a.getResources().getDisplayMetrics();
                cachedSize = new int[]{dm.widthPixels, dm.heightPixels};
            } catch (Throwable ignored) {
            }
        }
    }

    /** Reads the saved appearance (system, dark or light) from settings.json. */
    static boolean isAppDark(Activity a) {
        try {
            File file = new File(a.getFilesDir(), "settings.json");
            if (file.isFile()) {
                String text = new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8);
                String appearance = new JSONObject(text).optString("appearance", "system");
                if ("dark".equalsIgnoreCase(appearance)) return true;
                if ("light".equalsIgnoreCase(appearance)) return false;
            }
        } catch (Throwable ignored) {
        }
        return isSystemDark(a);
    }

    /** True when the saved VPN mode is Firefox. */
    static boolean isFirefoxMode(Context context) {
        try {
            File file = new File(context.getFilesDir(), "settings.json");
            if (file.isFile()) {
                String text = new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8);
                return "firefox".equalsIgnoreCase(new JSONObject(text).optString("mode", "aether"));
            }
        } catch (Throwable ignored) {
        }
        return false;
    }

    static boolean isAppFirefox(Activity a) {
        return isFirefoxMode(a);
    }

    /** Opens the system VPN permission dialog from the Activity. */
    public static void requestVpnConsent() {
        Activity a = mainActivity;
        if (a == null) return;
        try {
            if (a.isFinishing() || (Build.VERSION.SDK_INT >= 17 && a.isDestroyed())) return;
        } catch (Throwable ignored) {
        }
        a.runOnUiThread(() -> {
            try {
                Intent consent = VpnService.prepare(a);
                if (consent != null) a.startActivityForResult(consent, 0x5650);
            } catch (Throwable t) {
                Log.e("AetherVPN", "consent dialog failed", t);
            }
        });
    }

    public static void prepare(Activity a) {
        mainActivity = a;
        a.runOnUiThread(() -> {
            try {
                Window w = a.getWindow();
                if (Build.VERSION.SDK_INT >= 30) {
                    w.setDecorFitsSystemWindows(false);
                } else {
                    w.getDecorView().setSystemUiVisibility(
                            View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                                    | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                                    | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
                }
                w.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
                w.setStatusBarColor(Color.TRANSPARENT);
                w.setNavigationBarColor(Color.TRANSPARENT);
                if (Build.VERSION.SDK_INT >= 28) {
                    WindowManager.LayoutParams lp = w.getAttributes();
                    lp.layoutInDisplayCutoutMode =
                            WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
                    w.setAttributes(lp);
                }
                View decor = w.getDecorView();
                if (Build.VERSION.SDK_INT >= 30) {
                    Rect bounds = a.getWindowManager().getCurrentWindowMetrics().getBounds();
                    cachedSize = new int[]{bounds.width(), bounds.height()};
                } else {
                    DisplayMetrics dm = a.getResources().getDisplayMetrics();
                    cachedSize = new int[]{dm.widthPixels, dm.heightPixels};
                }
                decor.setOnApplyWindowInsetsListener((view, insets) -> {
                    cachedInsets = readInsets(insets);
                    cachedIme = readImeBottom(insets);
                    cachedSize = new int[]{view.getWidth(), view.getHeight()};
                    return insets;
                });
                decor.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) ->
                        cachedSize = new int[]{v.getWidth(), v.getHeight()});
                decor.requestApplyInsets();
                if (!askedNotifications && Build.VERSION.SDK_INT >= 33
                        && a.checkSelfPermission("android.permission.POST_NOTIFICATIONS")
                        != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                    decor.post(() -> {
                        if (askedNotifications) return;
                        askedNotifications = true;
                        try {
                            a.requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"}, 1);
                        } catch (Throwable ignored) {
                        }
                    });
                }
            } catch (Throwable t) {
                Log.w("AetherVPN", "prepare failed", t);
            }
        });
    }

    /**
     * Layout safe-area insets. The keyboard inset is deliberately excluded:
     * opening the IME must not shrink, rescale or re-centre the UI. The IME
     * height is reported separately and only pans the sign-in page when the
     * keyboard would cover its main button.
     */
    private static int[] readInsets(WindowInsets wi) {
        if (wi == null) return new int[]{0, 0, 0, 0};
        if (Build.VERSION.SDK_INT >= 30) {
            Insets i = wi.getInsetsIgnoringVisibility(
                    WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            return new int[]{i.left, i.top, i.right, i.bottom};
        }
        int left;
        int top;
        int right;
        int bottom;
        if (Build.VERSION.SDK_INT >= 29) {
            Insets stable = wi.getStableInsets();
            left = stable.left;
            top = stable.top;
            right = stable.right;
            bottom = stable.bottom;
        } else {
            left = wi.getSystemWindowInsetLeft();
            top = wi.getSystemWindowInsetTop();
            right = wi.getSystemWindowInsetRight();
            bottom = wi.getSystemWindowInsetBottom();
        }
        if (Build.VERSION.SDK_INT >= 28) {
            android.view.DisplayCutout cutout = wi.getDisplayCutout();
            if (cutout != null) {
                left = Math.max(left, cutout.getSafeInsetLeft());
                top = Math.max(top, cutout.getSafeInsetTop());
                right = Math.max(right, cutout.getSafeInsetRight());
                bottom = Math.max(bottom, cutout.getSafeInsetBottom());
            }
        }
        return new int[]{left, top, right, bottom};
    }

    private static int readImeBottom(WindowInsets wi) {
        if (wi == null) return 0;
        try {
            if (Build.VERSION.SDK_INT >= 30) {
                return Math.max(0, wi.getInsets(WindowInsets.Type.ime()).bottom);
            }
            if (Build.VERSION.SDK_INT >= 29) {
                return Math.max(0, wi.getSystemWindowInsetBottom() - wi.getStableInsets().bottom);
            }
        } catch (Throwable ignored) {
        }
        return 0;
    }

    /**
     * Safe-area insets, window size, screen density and keyboard height:
     * "left,top,right,bottom,width,height,density,imeBottom".
     */
    public static String insets() {
        int[] i = cachedInsets;
        int[] s = cachedSize;
        return i[0] + "," + i[1] + "," + i[2] + "," + i[3] + "," + s[0] + "," + s[1]
                + "," + cachedDensity + "," + cachedIme;
    }

    /** Blocks screenshots and the recent-apps thumbnail while sign-in is open. */
    public static void setSecureScreen(boolean secure) {
        Activity a = mainActivity;
        if (a == null) return;
        a.runOnUiThread(() -> {
            try {
                Window w = a.getWindow();
                if (w == null) return;
                if (secure) {
                    w.addFlags(WindowManager.LayoutParams.FLAG_SECURE);
                } else {
                    w.clearFlags(WindowManager.LayoutParams.FLAG_SECURE);
                }
            } catch (Throwable t) {
                Log.w("AetherVPN", "secure screen failed", t);
            }
        });
    }

    /** API level and animator duration scale: "api,scale". */
    public static String launchConfig() {
        float scale = 1f;
        try {
            Activity a = mainActivity;
            if (a != null) {
                scale = Settings.Global.getFloat(
                        a.getContentResolver(), Settings.Global.ANIMATOR_DURATION_SCALE, 1f);
            }
        } catch (Throwable ignored) {
        }
        if (Float.isNaN(scale) || scale < 0f) scale = 1f;
        return Build.VERSION.SDK_INT + "," + scale;
    }

    public static boolean splashActive() {
        return splashActive;
    }

    /** Called from the native UI once its first frames are on screen. */
    public static void onFirstFrame() {
        Activity a = mainActivity;
        if (a == null) return;
        try {
            if (Build.VERSION.SDK_INT >= 31) {
                a.runOnUiThread(() -> {
                    LaunchCover.dismiss();
                    try {
                        SplashExit.nativeReady();
                    } catch (Throwable t) {
                        Log.w("AetherVPN", "splash handover failed", t);
                    }
                });
            } else {
                a.runOnUiThread(LaunchCover::dismiss);
            }
        } catch (Throwable t) {
            Log.w("AetherVPN", "first frame post failed", t);
        }
    }

    public static void systemBars(Activity a, boolean dark, int color) {
        a.runOnUiThread(() -> {
            try {
                Window w = a.getWindow();
                w.setStatusBarColor(color);
                w.setNavigationBarColor(color);
                if (Build.VERSION.SDK_INT >= 30) {
                    WindowInsetsController c = w.getInsetsController();
                    if (c != null) {
                        int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                                | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                        c.setSystemBarsAppearance(dark ? 0 : mask, mask);
                    }
                } else {
                    View v = w.getDecorView();
                    int vis = v.getSystemUiVisibility();
                    int light = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
                            | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
                    v.setSystemUiVisibility(dark ? (vis & ~light) : (vis | light));
                }
            } catch (Throwable t) {
                Log.w("AetherVPN", "systemBars failed", t);
            }
        });
    }

    public static boolean isSystemDark(Activity a) {
        return (a.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES;
    }

    public static void start(Activity a) {
        try {
            Intent i = new Intent(a, AetherVpnService.class).setAction(AetherVpnService.ACTION_START);
            a.startForegroundService(i);
        } catch (Throwable t) {
            Log.e("AetherVPN", "start failed", t);
            error = "Could not start the VPN service.";
        }
    }

    public static void stop(Activity a) {
        try {
            Intent i = new Intent(a, AetherVpnService.class).setAction(AetherVpnService.ACTION_STOP);
            a.startService(i);
        } catch (Throwable t) {
            Log.e("AetherVPN", "stop failed", t);
        }
    }

    public static void moveToBack(Activity a) {
        a.runOnUiThread(() -> {
            try {
                a.moveTaskToBack(true);
            } catch (Throwable t) {
                Log.w("AetherVPN", "moveToBack failed", t);
            }
        });
    }

    public static void openUrl(Activity a, String url) {
        try {
            Intent i = new Intent(Intent.ACTION_VIEW);
            i.setData(android.net.Uri.parse(url));
            i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            a.startActivity(i);
        } catch (Throwable t) {
            Log.e("AetherVPN", "openUrl failed", t);
        }
    }

    private static final Object BACK_LOCK = new Object();
    private static boolean backConsumable = false;
    private static boolean backRequested = false;

    /** Native UI sets this while a page or popup wants the back key itself. */
    public static void setBackConsumable(Activity a, boolean consumable) {
        synchronized (BACK_LOCK) {
            backConsumable = consumable;
        }
    }

    private static boolean keyboardVisible(Activity a) {
        try {
            if (a == null) return false;
            Window w = a.getWindow();
            if (w == null) return false;
            WindowInsets wi = w.getDecorView().getRootWindowInsets();
            if (wi == null) return false;
            if (Build.VERSION.SDK_INT >= 30) {
                return wi.isVisible(WindowInsets.Type.ime());
            }
            if (Build.VERSION.SDK_INT >= 29) {
                return wi.getSystemWindowInsetBottom() > wi.getStableInsets().bottom;
            }
        } catch (Throwable ignored) {
        }
        return false;
    }

    /** Called by the Activity: true means the back key was consumed. */
    static boolean handleBackKey() {
        // If the IME is showing, Back closes only the keyboard and keeps the
        // current page open. Some devices pass the key to the Activity
        // before the IME handles it, which used to close the sign-in page.
        Activity a = mainActivity;
        if (a != null && keyboardVisible(a)) {
            keyboard(a, false);
            return true;
        }
        synchronized (BACK_LOCK) {
            if (!backConsumable) return false;
            backRequested = true;
            return true;
        }
    }

    /** Native UI polls this each frame and clears the request. */
    public static boolean takeBackRequested(Activity a) {
        synchronized (BACK_LOCK) {
            boolean requested = backRequested;
            backRequested = false;
            return requested;
        }
    }

    public static String firefoxStart(Activity a, boolean on) {
        if (a == null) return "No activity";
        return FirefoxCore.start(a.getApplicationContext(), on);
    }

    public static void firefoxStop(Activity a) {
        FirefoxCore.stop();
    }

    public static int firefoxApiPort(Activity a) {
        return FirefoxCore.apiPort();
    }

    public static boolean firefoxWarpAvailable(Activity a) {
        if (a == null) return false;
        return FirefoxCore.warpAvailable(a.getApplicationContext());
    }

    private static volatile boolean keyboardWanted = false;
    private static volatile int keyboardSeq = 0;

    /** Shows or hides the Android soft keyboard for the in-app sign-in fields. */
    @SuppressWarnings("deprecation")
    public static void keyboard(Activity a, boolean show) {
        if (a == null) return;
        keyboardWanted = show;
        final int seq = ++keyboardSeq;
        a.runOnUiThread(() -> {
            try {
                Window window = a.getWindow();
                if (window == null) return;
                View view = window.getDecorView();
                InputMethodManager imm = (InputMethodManager) a.getSystemService(Context.INPUT_METHOD_SERVICE);
                if (imm == null) return;
                if (show) {
                    if (!view.hasFocus()) view.requestFocus();
                    if (Build.VERSION.SDK_INT >= 30) {
                        WindowInsetsController c = window.getInsetsController();
                        if (c != null) c.show(WindowInsets.Type.ime());
                    }
                    imm.showSoftInput(view, InputMethodManager.SHOW_IMPLICIT);
                    // Some keyboards ignore SHOW_IMPLICIT after the user hid
                    // the keyboard with Back or the keyboard's hide key, so
                    // follow up with a forced request and one short retry.
                    imm.showSoftInput(view, InputMethodManager.SHOW_FORCED);
                    view.postDelayed(() -> {
                        if (!keyboardWanted || seq != keyboardSeq) return;
                        Activity act = mainActivity;
                        if (act == null || act != a) return;
                        try {
                            Window w = act.getWindow();
                            if (w == null) return;
                            View decor = w.getDecorView();
                            InputMethodManager m = (InputMethodManager) act.getSystemService(
                                    Context.INPUT_METHOD_SERVICE);
                            if (m == null) return;
                            if (Build.VERSION.SDK_INT >= 30) {
                                WindowInsetsController c = w.getInsetsController();
                                if (c != null) c.show(WindowInsets.Type.ime());
                            }
                            m.showSoftInput(decor, InputMethodManager.SHOW_FORCED);
                        } catch (Throwable ignored) {
                        }
                    }, 120);
                } else {
                    if (Build.VERSION.SDK_INT >= 30) {
                        WindowInsetsController c = window.getInsetsController();
                        if (c != null) c.hide(WindowInsets.Type.ime());
                    }
                    imm.hideSoftInputFromWindow(view.getWindowToken(), 0);
                }
            } catch (Throwable t) {
                Log.w("AetherVPN", "keyboard failed", t);
            }
        });
    }

    public static String status() {
        return state + "\u001f" + sanitize(stage) + "\u001f" + sanitize(error)
                + "\u001f" + downBps + "\u001f" + upBps + "\u001f" + uptime;
    }

    private static String sanitize(String s) {
        if (s == null) return "";
        return s.replace('\u001f', ' ').replace('\n', ' ').replace('\r', ' ');
    }

    public static void log(String message) {
        Log.i("AetherVPN", String.valueOf(message));
    }
}
