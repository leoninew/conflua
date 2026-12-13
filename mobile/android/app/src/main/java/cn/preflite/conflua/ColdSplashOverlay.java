package cn.preflite.conflua;

import android.app.Activity;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.Outline;
import android.graphics.Typeface;
import android.os.Handler;
import android.os.SystemClock;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewOutlineProvider;
import android.view.animation.DecelerateInterpolator;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;

final class ColdSplashOverlay {

    static final int LIGHT_SURFACE_COLOR = Color.parseColor("#F5F7FA");
    static final int DARK_SURFACE_COLOR = Color.parseColor("#0F1116");
    private static final int LIGHT_TEXT_COLOR = Color.parseColor("#0F172A");
    private static final int DARK_TEXT_COLOR = Color.parseColor("#F1F5F9");
    private static final int LIGHT_SPINNER_COLOR = Color.parseColor("#64748B");
    private static final int DARK_SPINNER_COLOR = Color.parseColor("#94A3B8");

    private static final long MIN_COLD_SPLASH_MS = 700L;
    private static final long MAX_COLD_SPLASH_MS = 4500L;
    private static final long MAX_CURTAIN_MS = 4500L;
    private static final long FALLBACK_AFTER_PAGE_FINISHED_MS = 450L;
    private static final long CURTAIN_FALLBACK_AFTER_PAGE_FINISHED_MS = 260L;
    private static final long CURTAIN_FADE_IN_MS = 110L;
    private static final long BRAND_CONTENT_FADE_IN_MS = 160L;
    private static final long FADE_OUT_MS = 200L;
    private static final long CURTAIN_FADE_OUT_MS = 180L;
    private static final long SPINNER_REVEAL_DELAY_MS = 220L;
    private static final long SPINNER_FADE_IN_MS = 180L;

    private final Handler handler;
    private boolean active;
    private boolean ready;
    private boolean transitionCurtain;
    private long startedAtMs;
    private View overlayView;
    private Runnable onBrandedSplashDismiss;
    private final Runnable dismissTask = () -> dismiss(true);
    private final Runnable fallbackTask = this::markReady;

    ColdSplashOverlay(Handler handler) {
        this.handler = handler;
    }

    static int surfaceColor(boolean dark) {
        return dark ? DARK_SURFACE_COLOR : LIGHT_SURFACE_COLOR;
    }

    boolean isActive() {
        return active && overlayView != null;
    }

    boolean isBrandedSplashActive() {
        return active && !transitionCurtain && overlayView != null;
    }

    void arm(boolean coldLaunch) {
        active = coldLaunch;
        ready = false;
        transitionCurtain = false;
    }

    void showIfArmed(Activity activity, Runnable onDismissStart) {
        if (!active || overlayView != null) {
            return;
        }
        ViewGroup content = activity.findViewById(android.R.id.content);
        if (content == null) {
            return;
        }
        FrameLayout overlay = new FrameLayout(activity);
        overlay.setBackgroundColor(DARK_SURFACE_COLOR);
        overlay.setClickable(true);
        overlay.setFocusable(true);

        LinearLayout center = new LinearLayout(activity);
        center.setOrientation(LinearLayout.VERTICAL);
        center.setGravity(Gravity.CENTER);

        ImageView icon = new ImageView(activity);
        icon.setImageResource(R.mipmap.ic_launcher);
        int iconSize = dp(activity, 76);
        int iconRadius = dp(activity, 18);
        icon.setOutlineProvider(new ViewOutlineProvider() {
            @Override
            public void getOutline(View view, Outline outline) {
                outline.setRoundRect(0, 0, view.getWidth(), view.getHeight(), iconRadius);
            }
        });
        icon.setClipToOutline(true);
        center.addView(icon, new LinearLayout.LayoutParams(iconSize, iconSize));

        TextView title = new TextView(activity);
        title.setText(R.string.app_name);
        title.setTextSize(TypedValue.COMPLEX_UNIT_SP, 22);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        title.setTextColor(DARK_TEXT_COLOR);
        LinearLayout.LayoutParams titleParams = new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        );
        titleParams.topMargin = dp(activity, 14);
        center.addView(title, titleParams);

        center.setAlpha(0f);
        center.setScaleX(0.96f);
        center.setScaleY(0.96f);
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
        center.animate()
            .alpha(1f)
            .scaleX(1f)
            .scaleY(1f)
            .setDuration(BRAND_CONTENT_FADE_IN_MS)
            .setInterpolator(new DecelerateInterpolator())
            .start();
        overlayView = overlay;
        onBrandedSplashDismiss = onDismissStart;
        startedAtMs = SystemClock.elapsedRealtime();
        handler.postDelayed(dismissTask, MAX_COLD_SPLASH_MS);
    }

    void showTransitionCurtain(Activity activity, boolean dark, boolean animateIn, Runnable onOpaque) {
        ViewGroup content = activity.findViewById(android.R.id.content);
        if (content == null) {
            if (onOpaque != null) {
                onOpaque.run();
            }
            return;
        }
        if (active && overlayView != null) {
            overlayView.animate().cancel();
            overlayView.setAlpha(1f);
            overlayView.bringToFront();
            ready = false;
            handler.removeCallbacks(fallbackTask);
            handler.removeCallbacks(dismissTask);
            handler.postDelayed(dismissTask, transitionCurtain ? MAX_CURTAIN_MS : MAX_COLD_SPLASH_MS);
            if (onOpaque != null) {
                onOpaque.run();
            }
            return;
        }

        FrameLayout overlay = new FrameLayout(activity);
        overlay.setBackgroundColor(surfaceColor(dark));
        overlay.setClickable(true);
        overlay.setFocusable(true);

        ProgressBar spinner = new ProgressBar(activity, null, android.R.attr.progressBarStyle);
        spinner.setIndeterminate(true);
        spinner.setIndeterminateTintList(ColorStateList.valueOf(dark ? DARK_SPINNER_COLOR : LIGHT_SPINNER_COLOR));
        spinner.setAlpha(0f);
        int spinnerSize = dp(activity, 28);
        FrameLayout.LayoutParams spinnerParams = new FrameLayout.LayoutParams(
            spinnerSize,
            spinnerSize,
            Gravity.CENTER
        );
        overlay.addView(spinner, spinnerParams);

        content.addView(
            overlay,
            new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        );
        overlayView = overlay;
        active = true;
        ready = false;
        transitionCurtain = true;
        startedAtMs = SystemClock.elapsedRealtime();
        handler.removeCallbacks(fallbackTask);
        handler.removeCallbacks(dismissTask);
        handler.postDelayed(dismissTask, MAX_CURTAIN_MS);

        spinner.animate()
            .alpha(0.75f)
            .setStartDelay(SPINNER_REVEAL_DELAY_MS)
            .setDuration(SPINNER_FADE_IN_MS)
            .setInterpolator(new DecelerateInterpolator())
            .start();

        if (animateIn) {
            overlay.setAlpha(0f);
            overlay.animate()
                .alpha(1f)
                .setDuration(CURTAIN_FADE_IN_MS)
                .setInterpolator(new DecelerateInterpolator())
                .withEndAction(() -> {
                    if (onOpaque != null) {
                        onOpaque.run();
                    }
                })
                .start();
        } else {
            overlay.setAlpha(1f);
            if (onOpaque != null) {
                onOpaque.run();
            }
        }
    }

    void bringToFront() {
        if (active && overlayView != null) {
            overlayView.bringToFront();
        }
    }

    void scheduleFallbackReady() {
        if (active && !ready) {
            handler.removeCallbacks(fallbackTask);
            long delay = transitionCurtain
                ? CURTAIN_FALLBACK_AFTER_PAGE_FINISHED_MS
                : FALLBACK_AFTER_PAGE_FINISHED_MS;
            handler.postDelayed(fallbackTask, delay);
        }
    }

    void markReady() {
        if (!active || ready) {
            return;
        }
        ready = true;
        handler.removeCallbacks(fallbackTask);
        long minMs = transitionCurtain ? 0L : MIN_COLD_SPLASH_MS;
        long elapsed = SystemClock.elapsedRealtime() - startedAtMs;
        long remaining = Math.max(0L, minMs - elapsed);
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
        boolean wasCurtain = transitionCurtain;
        active = false;
        ready = false;
        transitionCurtain = false;
        View overlay = overlayView;
        overlayView = null;
        Runnable dismissCallback = onBrandedSplashDismiss;
        onBrandedSplashDismiss = null;
        if (dismissCallback != null) {
            dismissCallback.run();
        }
        if (overlay == null) {
            return;
        }
        overlay.animate().cancel();
        if (animate && overlay.getParent() instanceof ViewGroup) {
            overlay.animate()
                .alpha(0f)
                .setDuration(wasCurtain ? CURTAIN_FADE_OUT_MS : FADE_OUT_MS)
                .setInterpolator(new DecelerateInterpolator())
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
