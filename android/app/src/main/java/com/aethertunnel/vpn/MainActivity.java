package com.aethertunnel.vpn;

import android.app.NativeActivity;
import android.os.Build;
import android.os.Bundle;
import android.view.KeyEvent;

/** NativeActivity subclass that makes the hardware back button work. */
public class MainActivity extends NativeActivity {
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        // Prepare the window and fresh metrics before the native UI starts,
        // so the first frame has the right colours, insets and scale.
        Bridge.init(this);
        Bridge.prepare(this);
        super.onCreate(savedInstanceState);
        if (Build.VERSION.SDK_INT >= 31) {
            try {
                SplashExit.install(this);
            } catch (Throwable t) {
                Bridge.splashActive = false;
                android.util.Log.w("AetherVPN", "splash exit hook failed", t);
            }
        }
        LaunchCover.install(this);
        Bridge.uiActive = true;
        if (Build.VERSION.SDK_INT >= 33) {
            try {
                getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                        0,
                        () -> {
                            if (!Bridge.handleBackKey()) moveTaskToBack(true);
                        });
            } catch (Throwable t) {
                android.util.Log.e("AetherVPN", "back callback register failed", t);
            }
        }
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (event.getKeyCode() == KeyEvent.KEYCODE_BACK) {
            if (event.getAction() == KeyEvent.ACTION_UP) {
                if (!Bridge.handleBackKey()) moveTaskToBack(true);
            }
            return true;
        }
        return super.dispatchKeyEvent(event);
    }

    @Override
    public void onBackPressed() {
        if (!Bridge.handleBackKey()) moveTaskToBack(true);
    }

    @Override
    protected void onResume() {
        super.onResume();
        Bridge.uiActive = true;
    }

    @Override
    protected void onPause() {
        super.onPause();
        Bridge.uiActive = false;
    }

    @Override
    protected void onDestroy() {
        if (Build.VERSION.SDK_INT >= 31) {
            try {
                SplashExit.dismiss();
            } catch (Throwable ignored) {
            }
        }
        LaunchCover.dismiss();
        super.onDestroy();
    }
}
