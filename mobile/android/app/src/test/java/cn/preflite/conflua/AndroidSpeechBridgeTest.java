package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import java.util.Locale;
import org.junit.Test;

public final class AndroidSpeechBridgeTest {

    @Test
    public void resolvesChineseEnglishAndFallbackLocales() {
        assertEquals(Locale.SIMPLIFIED_CHINESE, AndroidSpeechBridge.resolveLocale("zh-CN"));
        assertEquals(Locale.SIMPLIFIED_CHINESE, AndroidSpeechBridge.resolveLocale("zh"));
        assertEquals(Locale.SIMPLIFIED_CHINESE, AndroidSpeechBridge.resolveLocale(""));
        assertEquals(Locale.SIMPLIFIED_CHINESE, AndroidSpeechBridge.resolveLocale(null));
        assertEquals(Locale.US, AndroidSpeechBridge.resolveLocale("en"));
        assertEquals(Locale.US, AndroidSpeechBridge.resolveLocale("en-US"));
    }

    @Test
    public void normalizesUtteranceIdAndBuildsEventJson() {
        assertNull(AndroidSpeechBridge.normalizeUtteranceId(null));
        assertNull(AndroidSpeechBridge.normalizeUtteranceId("   "));
        assertEquals("utt-1", AndroidSpeechBridge.normalizeUtteranceId("  utt-1  "));
        assertEquals(
            "{\"utteranceId\":\"utt-1\",\"state\":\"done\"}",
            AndroidSpeechBridge.buildStateEventDetailJson("utt-1", AndroidSpeechBridge.STATE_DONE)
        );
    }
}
