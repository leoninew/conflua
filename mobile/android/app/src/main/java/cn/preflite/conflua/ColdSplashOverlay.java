package cn.preflite.conflua;

import android.app.Activity;
import android.graphics.Color;
import android.graphics.Typeface;
import android.os.Handler;
import android.os.SystemClock;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

final class ColdSplashOverlay {

    private static final long MIN_COLD_SPLASH_MS = 700;
    private static final long MAX_COLD_SPLASH_MS = 4500;
    private static final long FALLBACK_AFTER_PAGE_FINISHED_MS = 450;
    private static final long FADE_OUT_MS = 200L;

    private final Handler handler;
    private boolean active;
    private boolean ready;
    private long startedAtMs;
    private View overlayView;
    private final Runnable dismissTask = () -> dismiss(true);
    private final Runnable fallbackTask = this::markReady;

    ColdSplashOverlay(Handler handler) {
        this.handler = handler;
    }

    void arm(boolean coldLaunch) {
        active = coldLaunch;
        ready = false;
    }

    void showIfArmed(Activity activity, boolean dark) {
        if (!active || overlayView != null) {
            return;
        }
        ViewGroup content = activity.findViewById(android.R.id.content);
        if (content == null) {
            return;
        }
        FrameLayout overlay = new FrameLayout(activity);
        overlay.setBackgroundColor(dark ? Color.parseColor("#0F1116") : Color.parseColor("#F5F7FA"));
        overlay.setClickable(true);
        overlay.setFocusable(true);

        LinearLayout center = new LinearLayout(activity);
        center.setOrientation(LinearLayout.VERTICAL);
        center.setGravity(Gravity.CENTER);

        ImageView icon = new ImageView(activity);
        icon.setImageResource(R.mipmap.ic_launcher);
        int iconSize = dp(activity, 76);
        center.addView(icon, new LinearLayout.LayoutParams(iconSize, iconSize));

        TextView title = new TextView(activity);
        title.setText(R.string.app_name);
        title.setTextSize(TypedValue.COMPLEX_UNIT_SP, 22);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        title.setTextColor(dark ? Color.parseColor("#F1F5F9") : Color.parseColor("#0F172A"));
        LinearLayout.LayoutParams titleParams = new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        );
        titleParams.topMargin = dp(activity, 14);
        center.addView(title, titleParams);

        FrameLayout.LayoutParams centerParams = new FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
            Gravity.CENTER
        );
        overlay.addView(center, centerParams);
        content.addView(
            overlay,
            new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        );
        overlayView = overlay;
        startedAtMs = SystemClock.elapsedRealtime();
        handler.postDelayed(dismissTask, MAX_COLD_SPLASH_MS);
    }

    void scheduleFallbackReady() {
        if (active && !ready) {
            handler.removeCallbacks(fallbackTask);
            handler.postDelayed(fallbackTask, FALLBACK_AFTER_PAGE_FINISHED_MS);
        }
    }

    void markReady() {
        if (!active || ready) {
            return;
        }
        ready = true;
        handler.removeCallbacks(fallbackTask);
        long elapsed = SystemClock.elapsedRealtime() - startedAtMs;
        long remaining = Math.max(0L, MIN_COLD_SPLASH_MS - elapsed);
        handler.removeCallbacks(dismissTask);
        if (remaining == 0L) {
            dismiss(true);
        } else {
            handler.postDelayed(dismissTask, remaining);
        }
    }

    void dismiss(boolean animate) {
        handler.removeCallbacks(dismissTask);
        handler.removeCallbacks(fallbackTask);
        active = false;
        View overlay = overlayView;
        overlayView = null;
        if (overlay == null) {
            return;
        }
        if (animate && overlay.getParent() instanceof ViewGroup) {
            overlay.animate()
                .alpha(0f)
                .setDuration(FADE_OUT_MS)
                .withEndAction(() -> removeFromParent(overlay))
                .start();
            return;
        }
        removeFromParent(overlay);
    }

    private static int dp(Activity activity, int value) {
        return Math.round(
            TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_DIP,
                value,
                activity.getResources().getDisplayMetrics()
            )
        );
    }

    private static void removeFromParent(View view) {
        if (view.getParent() instanceof ViewGroup parent) {
            parent.removeView(view);
        }
    }
}
