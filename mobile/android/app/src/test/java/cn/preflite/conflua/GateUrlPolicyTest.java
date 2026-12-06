package cn.preflite.conflua;

import static cn.preflite.conflua.GateUrlPolicy.Navigation.BLOCKED;
import static cn.preflite.conflua.GateUrlPolicy.Navigation.EXTERNAL;
import static cn.preflite.conflua.GateUrlPolicy.Navigation.GATE;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import org.junit.Test;

public class GateUrlPolicyTest {

    @Test
    public void normalizesHttpsOrigins() {
        assertEquals("https://gate.example", GateUrlPolicy.normalize("  HTTPS://GATE.Example:443/  "));
        assertEquals("https://gate.example:8443", GateUrlPolicy.normalize("https://gate.example:8443/"));
        assertEquals("https://192.168.1.20:8443", GateUrlPolicy.normalize("https://192.168.1.20:8443"));
        assertEquals("https://[2001:db8::1]", GateUrlPolicy.normalize("https://[2001:0db8:0:0:0:0:0:1]/"));
        assertEquals("https://[::ffff:c000:201]", GateUrlPolicy.normalize("https://[::ffff:192.0.2.1]"));
    }

    @Test
    public void rejectsUrlsThatAreNotHttpsOrigins() {
        String[] invalid = {
            null, "", "gate.example", "http://gate.example", "javascript:void(0)", "file:///android_asset/public/index.html",
            "https:///gate.example", "https://user@gate.example", "https://gate.example/remote", "https://gate.example//",
            "https://gate.example?", "https://gate.example/#", "https://gate.example:", "https://gate.example:0",
            "https://gate.example:65536", "https://invalid_host", "https://gate.example\\evil.example", "https://%67ate.example",
            "https://[fe80::1%25eth0]", "https://0177.0.0.1", "https://0x7f000001", "https://999.1.1.1"
        };
        for (String value : invalid) {
            assertNull(value, GateUrlPolicy.normalize(value));
        }
    }

    @Test
    public void recognizesOnlyTheActiveGateOrigin() {
        String gate = GateUrlPolicy.configuredOrigin("https://GATE.example:8443/");
        assertEquals(GATE, GateUrlPolicy.classify("https://gate.example:8443/remote/pair?request=123#form", gate));
        assertEquals(EXTERNAL, GateUrlPolicy.classify("https://gate.example/", gate));
        assertEquals(EXTERNAL, GateUrlPolicy.classify("http://gate.example:8443/", gate));
        assertEquals(EXTERNAL, GateUrlPolicy.classify("https://sub.gate.example:8443/", gate));
        assertEquals(EXTERNAL, GateUrlPolicy.classify("https://gate.example.evil.example:8443/", gate));
        assertEquals(EXTERNAL, GateUrlPolicy.classify(GateUrlPolicy.DEFAULT_ORIGIN, gate));
        assertEquals(GATE, GateUrlPolicy.classify("https://[::1]:443/remote", "https://[::1]"));
    }

    @Test
    public void classifiesExternalWebLinksAndBlocksOtherSchemes() {
        String gate = GateUrlPolicy.DEFAULT_ORIGIN;
        assertEquals(EXTERNAL, GateUrlPolicy.classify("https://github.com/leoninew/conflua", gate));
        assertEquals(EXTERNAL, GateUrlPolicy.classify("http://example.org/help", gate));
        assertEquals(BLOCKED, GateUrlPolicy.classify("file:///android_asset/public/index.html", gate));
        assertEquals(BLOCKED, GateUrlPolicy.classify("intent://gate.example", gate));
        assertEquals(BLOCKED, GateUrlPolicy.classify("https://gate.example@other.example", gate));
        assertEquals(BLOCKED, GateUrlPolicy.classify("javascript:void(0)", gate));
    }

    @Test
    public void fallsBackToDefaultForMissingOrInvalidStoredValues() {
        assertEquals("https://conflua.preflite.cn", GateUrlPolicy.configuredOrigin(null));
        assertEquals("https://conflua.preflite.cn", GateUrlPolicy.configuredOrigin("file:///settings"));
        assertEquals("https://conflua.preflite.cn", GateUrlPolicy.configuredOrigin(" "));
        assertEquals("https://another-gate.example", GateUrlPolicy.configuredOrigin("https://another-gate.example/"));
    }
}
