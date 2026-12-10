package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public final class DeviceLabelResolverTest {

    @Test
    public void resolvesFirstValidCandidateIgnoringBlankAndUnknown() {
        assertEquals("", DeviceLabelResolver.resolveDeviceName((String[]) null));
        assertEquals("", DeviceLabelResolver.resolveDeviceName(null, "", "   ", "unknown", "UNKNOWN"));
        assertEquals("Pixel 9 Pro", DeviceLabelResolver.resolveDeviceName(null, "unknown", "  Pixel\t9\nPro  ", "Fallback"));
    }

    @Test
    public void formatsAndSanitizesControlCharacters() {
        assertEquals("Conflua Android", DeviceLabelResolver.formatDeviceLabel(null));
        assertEquals("Conflua Android", DeviceLabelResolver.formatDeviceLabel("   "));
        assertEquals("Conflua Android", DeviceLabelResolver.formatDeviceLabel("Unknown"));
        assertEquals("Conflua Android", DeviceLabelResolver.formatDeviceLabel("\u0000\u0007\n\t"));
        assertEquals("Conflua Android from My Phone", DeviceLabelResolver.formatDeviceLabel("My\u0000\n\tPhone"));
    }

    @Test
    public void truncatesWithoutSplittingSurrogatePairs() {
        // Prefix "Conflua Android from " is 21 chars; remaining budget is 43 chars.
        // 42 ASCII chars + one 2-char emoji (44 chars total) must truncate to 42 chars, never leaving a lone high surrogate.
        String input = "A".repeat(42) + "\uD83D\uDE80";
        String formatted = DeviceLabelResolver.formatDeviceLabel(input);

        assertEquals("Conflua Android from " + "A".repeat(42), formatted);
        assertTrue(formatted.length() <= 64);
        assertFalse(Character.isHighSurrogate(formatted.charAt(formatted.length() - 1)));
    }
}
