package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class ColdSplashOverlayTest {

    @Test
    public void curtainTimeoutCoversLoadTimeoutGuard() {
        assertEquals(10_500L, ColdSplashOverlay.MAX_CURTAIN_MS);
        assertTrue(ColdSplashOverlay.MAX_CURTAIN_MS >= LoadTimeoutGuard.DEFAULT_TIMEOUT_MS);
    }

    @Test
    public void curtainFallbackAllowsSpaRouteReadiness() {
        assertEquals(2_500L, ColdSplashOverlay.CURTAIN_FALLBACK_AFTER_PAGE_FINISHED_MS);
        assertTrue(ColdSplashOverlay.CURTAIN_FALLBACK_AFTER_PAGE_FINISHED_MS < ColdSplashOverlay.MAX_CURTAIN_MS);
    }

    @Test
    public void coldSplashDismissesImmediatelyWhenReady() {
        assertEquals(0L, ColdSplashOverlay.MIN_COLD_SPLASH_MS);
    }

    @Test
    public void surfaceColorFollowsThemeWithoutAndroidStubs() {
        assertEquals(ColdSplashOverlay.DARK_SURFACE_COLOR, ColdSplashOverlay.surfaceColor(true));
        assertEquals(ColdSplashOverlay.LIGHT_SURFACE_COLOR, ColdSplashOverlay.surfaceColor(false));
    }
}
