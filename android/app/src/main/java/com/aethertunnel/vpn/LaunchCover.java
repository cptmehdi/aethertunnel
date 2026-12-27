package com.aethertunnel.vpn;

import android.app.Activity;
import android.app.Dialog;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.graphics.drawable.ColorDrawable;
import android.os.Build;
import android.util.Log;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowManager;
import android.widget.FrameLayout;

/**
 * NativeActivity hands its window surface directly to OpenGL, so the window
 * is black for a moment between the system starting window and the first
 * native frame. This non-interactive full-screen dialog paints the app
 * background and the brand badge over that gap on every Android version.
 * Once the native UI has presented its first frames (same background and
 * badge), the dialog is dismissed and the native opening animation takes
 * over seamlessly.
 */
final class LaunchCover {
    private static Dialog cover;

    private LaunchCover() {}

    static void install(Activity activity) {
        try {
            boolean dark = Bridge.isAppDark(activity);
            boolean firefox = Bridge.isAppFirefox(activity);
            int bg = firefox
                    ? (dark ? Bridge.WINDOW_BG_DARK_FIREFOX : Bridge.WINDOW_BG_LIGHT_FIREFOX)
                    : (dark ? Bridge.WINDOW_BG_DARK : Bridge.WINDOW_BG_LIGHT);
            Dialog dialog = new Dialog(activity, R.style.LaunchCoverTheme);
            dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
            dialog.setCancelable(false);
            dialog.setCanceledOnTouchOutside(false);
            FrameLayout root = new FrameLayout(activity);
            root.setBackgroundColor(bg);
            root.addView(new BadgeView(activity), new FrameLayout.LayoutParams(
                    FrameLayout.LayoutParams.MATCH_PARENT,
                    FrameLayout.LayoutParams.MATCH_PARENT));
            dialog.setContentView(root, new ViewGroup.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT));
            Window w = dialog.getWindow();
            if (w != null) {
                w.setBackgroundDrawable(new ColorDrawable(bg));
                w.setWindowAnimations(0);
                w.clearFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
                w.addFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                        | WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE
                        | WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
                w.setStatusBarColor(Color.TRANSPARENT);
                w.setNavigationBarColor(Color.TRANSPARENT);
                if (Build.VERSION.SDK_INT >= 28) {
                    WindowManager.LayoutParams lp = w.getAttributes();
                    lp.layoutInDisplayCutoutMode =
                            WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
                    w.setAttributes(lp);
                }
                int vis = View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                        | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION;
                if (!dark) {
                    vis |= View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
                            | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
                }
                w.getDecorView().setSystemUiVisibility(vis);
            }
            dialog.show();
            if (w != null) {
                w.setLayout(WindowManager.LayoutParams.MATCH_PARENT,
                        WindowManager.LayoutParams.MATCH_PARENT);
            }
            cover = dialog;
        } catch (Throwable t) {
            Log.w("AetherVPN", "launch cover failed", t);
        }
    }

    /** Removes the cover once the native UI has presented its first frames. */
    static void dismiss() {
        Dialog d = cover;
        cover = null;
        if (d != null) {
            try {
                d.dismiss();
            } catch (Throwable ignored) {
            }
        }
    }

    /**
     * Draws the same circular badge as the system splash on Android 12+
     * (160dp disc, launcher mark drawn on a 240dp box and clipped to the
     * disc, matching how the framework renders the splash icon) and the
     * compact 108dp badge with the accent dot on older versions.
     */
    private static final class BadgeView extends View {
        private final Paint disc = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint edge = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint mark = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
        private final Bitmap glyph;
        private final float density;
        private final boolean modern;
        private final RectF dst = new RectF();
        private final Path clip = new Path();

        BadgeView(Activity activity) {
            super(activity);
            density = activity.getResources().getDisplayMetrics().density;
            modern = Build.VERSION.SDK_INT >= 31;
            disc.setColor(0xFF1A1E30);
            edge.setStyle(Paint.Style.STROKE);
            edge.setStrokeWidth(1.0f * density);
            edge.setColor(Color.argb(46, 225, 231, 255));
            Bitmap decoded = null;
            try {
                BitmapFactory.Options options = new BitmapFactory.Options();
                options.inScaled = false;
                decoded = BitmapFactory.decodeResource(
                        activity.getResources(), R.mipmap.ic_launcher_foreground, options);
            } catch (Throwable ignored) {
            }
            glyph = decoded;
        }

        @Override
        protected void onDraw(Canvas canvas) {
            float cx = getWidth() * 0.5f;
            float cy = getHeight() * 0.5f;
            float r = (modern ? 80f : 54f) * density;
            canvas.drawCircle(cx, cy, r, disc);
            if (!modern) {
                canvas.drawCircle(cx, cy, r - 0.6f * density, edge);
            }
            if (glyph != null) {
                float side = (modern ? 240f : 129.6f) * density;
                dst.set(cx - side * 0.5f, cy - side * 0.5f, cx + side * 0.5f, cy + side * 0.5f);
                if (modern) {
                    clip.reset();
                    clip.addCircle(cx, cy, r, Path.Direction.CW);
                    canvas.save();
                    canvas.clipPath(clip);
                    canvas.drawBitmap(glyph, null, dst, mark);
                    canvas.restore();
                } else {
                    canvas.drawBitmap(glyph, null, dst, mark);
                }
            }
        }
    }
}
