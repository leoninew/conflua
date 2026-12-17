package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;

import java.util.Arrays;
import java.util.Collections;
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

    @Test
    public void buildsVoiceInputEventJsonAndExtractsFirstNonEmptyMatch() {
        assertFalse(AndroidSpeechBridge.isSpeechInputSupported(null));
        assertNull(AndroidSpeechBridge.extractFirstSpeechResult(null));
        assertNull(AndroidSpeechBridge.extractFirstNonEmpty(null));
        assertNull(AndroidSpeechBridge.extractFirstNonEmpty(Collections.emptyList()));
        assertNull(AndroidSpeechBridge.extractFirstNonEmpty(Arrays.asList("   ", "")));
        assertEquals(
            "hello world",
            AndroidSpeechBridge.extractFirstNonEmpty(Arrays.asList(" ", "  hello world  ", "second"))
        );

        assertEquals(
            "{\"requestId\":\"req-1\",\"status\":\"result\",\"text\":\"你好\",\"error\":\"\"}",
            AndroidSpeechBridge.buildVoiceInputEventDetailJson("req-1", "result", "你好", "")
        );
        assertEquals(
            "{\"requestId\":\"req-2\",\"status\":\"cancelled\",\"text\":\"\",\"error\":\"\"}",
            AndroidSpeechBridge.buildVoiceInputEventDetailJson("req-2", "cancelled", null, null)
        );
    }
}
