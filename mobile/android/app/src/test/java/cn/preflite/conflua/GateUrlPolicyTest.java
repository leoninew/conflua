package cn.preflite.conflua;

import static cn.preflite.conflua.GateUrlPolicy.Navigation.BLOCKED;
import static cn.preflite.conflua.GateUrlPolicy.Navigation.EXTERNAL;
import static cn.preflite.conflua.GateUrlPolicy.Navigation.GATE;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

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
    public void stripsSingleTrailingDotFromHostnames() {
        assertEquals("http://pc.local:9082", GateUrlPolicy.normalize("http://pc.local.:9082"));
        assertEquals("http://localhost:9082", GateUrlPolicy.normalize("http://localhost.:9082"));
        assertEquals("https://conflua.preflite.cn", GateUrlPolicy.normalize("https://conflua.preflite.cn."));
        assertTrue(GateUrlPolicy.isLocalNetworkOrigin("http://pc.local.:9082"));
        assertEquals(GATE, GateUrlPolicy.classify("http://pc.local.:9082/api", "http://pc.local:9082"));
    }

    @Test
    public void rejectsInvalidTrailingDots() {
        assertNull(GateUrlPolicy.normalize("https://."));
        assertNull(GateUrlPolicy.normalize("https://.."));
        assertNull(GateUrlPolicy.normalize("https://gate.example.."));
        assertNull(GateUrlPolicy.normalize("http://localhost..:9082"));
        assertNull(GateUrlPolicy.normalize("https://192.168.1.20."));
    }

    @Test
    public void rejectsMalformedOrNonOriginUrls() {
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
    public void normalizesOnlyWhitelistedCleartextOrigins() {
        for (String host : new String[] {
            "10.0.0.0", "10.255.255.255", "127.0.0.0", "127.255.255.255", "172.16.0.0", "172.31.255.255",
            "192.168.0.0", "192.168.255.255", "[::1]", "[fc00::]", "[fdff:ffff::1]", "[fe80::]", "[febf:ffff::1]",
            "localhost", "workstation.local", "host.office.local"
        }) {
            String url = "http://" + host;
            assertEquals(url, GateUrlPolicy.normalize(" HTTP://" + host + ":80/ "));
            assertTrue(url, GateUrlPolicy.isPrivateLanOrigin(url));
            assertFalse(host, GateUrlPolicy.isPrivateLanOrigin("https://" + host));
            assertTrue(host, GateUrlPolicy.isLocalNetworkOrigin("https://" + host));
        }
        assertEquals("http://pc.local:9082", GateUrlPolicy.normalize("HTTP://PC.Local:9082/"));
        assertEquals("http://[::1]", GateUrlPolicy.normalize("http://[0:0:0:0:0:0:0:1]:80/"));
        assertEquals("https://xn--bcher-kva.example", GateUrlPolicy.normalize("https://bücher.example"));
        assertFalse(GateUrlPolicy.isLocalNetworkOrigin("https://gate.example"));
    }

    @Test
    public void rejectsPublicCleartextAndAmbiguousRepresentations() {
        for (String host : new String[] {
            "0.0.0.0", "9.255.255.255", "11.0.0.0", "126.255.255.255", "128.0.0.0", "169.254.1.1", "172.15.255.255",
            "172.32.0.0", "192.167.255.255", "192.169.0.0", "100.64.0.1", "8.8.8.8", "224.0.0.1", "[::]", "[::2]",
            "[fbff::1]", "[fe00::1]", "[fe7f::1]", "[fec0::1]", "[2001:db8::1]", "[::ffff:8.8.8.8]", "[::ffff:808:808]",
            "[::ffff:127.0.0.1]", "[::192.168.1.2]", "example.com", "local", "pc.local.example", "notlocalhost",
            "pc.local@evil.test", "pc..local", "-abc.local", "[fe80::1%25wlan0]", "2130706433", "127.1", "0177.0.0.1",
            "0x7f.0.0.1", "192.168.1.256", "localhost:0", "localhost:-1", "localhost:+80", "localhost:65536", "localhost%2f.evil"
        }) {
            assertNull(host, GateUrlPolicy.normalize("http://" + host));
            assertFalse(host, GateUrlPolicy.isPrivateLanOrigin("http://" + host));
        }
    }

    @Test
    public void restrictsLanNavigationAndResourceOrigins() {
        String lan = "http://pc.local:9082";
        assertEquals(GATE, GateUrlPolicy.classify(lan + "/", lan));
        assertEquals(GATE, GateUrlPolicy.classify("HTTP://PC.Local:9082/static/?tab=1", lan));
        assertEquals(GATE, GateUrlPolicy.classify("http://[fd00:0::1]:80/api", "http://[fd00::1]"));
        assertEquals(EXTERNAL, GateUrlPolicy.classify("https://pc.local:9082/", lan));
        assertEquals(EXTERNAL, GateUrlPolicy.classify("https://outside.example/", lan));
        for (String target : new String[] {"http://pc.local", "http://pc.local:9083", "http://10.0.0.2", "http://outside.example"}) {
            assertEquals(BLOCKED, GateUrlPolicy.classify(target + "/api", lan));
        }
        assertEquals(BLOCKED, GateUrlPolicy.classify(lan, GateUrlPolicy.DEFAULT_ORIGIN));
    }

    @Test
    public void recognizesOnlyTheActiveGateOrigin() {
        String gate = GateUrlPolicy.configuredOrigin("https://GATE.example:8443/");
        assertEquals(GATE, GateUrlPolicy.classify("https://gate.example:8443/remote/pair?request=123#form", gate));
        assertEquals(EXTERNAL, GateUrlPolicy.classify("https://gate.example/", gate));
        assertEquals(BLOCKED, GateUrlPolicy.classify("http://gate.example:8443/", gate));
        assertEquals(EXTERNAL, GateUrlPolicy.classify("https://sub.gate.example:8443/", gate));
        assertEquals(EXTERNAL, GateUrlPolicy.classify("https://gate.example.evil.example:8443/", gate));
        assertEquals(EXTERNAL, GateUrlPolicy.classify(GateUrlPolicy.DEFAULT_ORIGIN, gate));
        assertEquals(GATE, GateUrlPolicy.classify("https://[::1]:443/remote", "https://[::1]"));
    }

    @Test
    public void classifiesExternalWebLinksAndBlocksOtherSchemes() {
        String gate = GateUrlPolicy.DEFAULT_ORIGIN;
        assertEquals(EXTERNAL, GateUrlPolicy.classify("https://github.com/leoninew/conflua", gate));
        assertEquals(BLOCKED, GateUrlPolicy.classify("http://example.org/help", gate));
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

    @Test
    public void parsesLanAndGatePairingLinks() {
        GateUrlPolicy.ParsedHost lan = GateUrlPolicy.parseHostInput("  http://192.168.1.20:9082/static/  ");
        assertEquals(new GateUrlPolicy.ParsedHost("lan", "http://192.168.1.20:9082", null), lan);
        assertEquals("http://192.168.1.20:9082", lan.entryUrl());
        assertEquals("192.168.1.20:9082", lan.defaultLabel());

        GateUrlPolicy.ParsedHost lanLocal = GateUrlPolicy.parseHostInput("http://pc.local:9082");
        assertEquals(new GateUrlPolicy.ParsedHost("lan", "http://pc.local:9082", null), lanLocal);

        GateUrlPolicy.ParsedHost gatePair = GateUrlPolicy.parseHostInput(
            "https://conflua.preflite.cn/remote/pair?instance=inst_9f2a8c"
        );
        assertEquals(new GateUrlPolicy.ParsedHost("gate", "https://conflua.preflite.cn", "inst_9f2a8c"), gatePair);
        assertEquals("https://conflua.preflite.cn/remote/pair?instance=inst_9f2a8c", gatePair.entryUrl());
        assertEquals("inst_9f2a8c", gatePair.defaultLabel());

        GateUrlPolicy.ParsedHost gateRootQuery = GateUrlPolicy.parseHostInput(
            "HTTPS://Conflua.Preflite.cn/?instance=Host-01"
        );
        assertEquals(new GateUrlPolicy.ParsedHost("gate", "https://conflua.preflite.cn", "Host-01"), gateRootQuery);

        GateUrlPolicy.ParsedHost gateBare = GateUrlPolicy.parseHostInput("https://conflua.preflite.cn");
        assertEquals(new GateUrlPolicy.ParsedHost("gate", "https://conflua.preflite.cn", null), gateBare);
        assertFalse(gateBare.isDevice());
        assertEquals("https://conflua.preflite.cn", gateBare.entryUrl());
        assertEquals("conflua.preflite.cn", gateBare.defaultLabel());

        GateUrlPolicy.ParsedHost bareInstance = GateUrlPolicy.parseHostInput(
            "  pc_office_01  ",
            "https://gate.my-team.example:8443"
        );
        assertEquals(
            new GateUrlPolicy.ParsedHost("gate", "https://gate.my-team.example:8443", "pc_office_01"),
            bareInstance
        );
        assertTrue(bareInstance.isDevice());
        assertEquals("https://gate.my-team.example:8443/remote/pair?instance=pc_office_01", bareInstance.entryUrl());

        assertEquals("https://gate.example", GateUrlPolicy.normalizeGateOrigin("HTTPS://Gate.Example:443/"));
        assertNull(GateUrlPolicy.normalizeGateOrigin("http://192.168.1.20:9082"));
        assertNull(GateUrlPolicy.normalizeGateOrigin("https://gate.example/remote/pair?instance=abcd"));
    }

    @Test
    public void rejectsUnsafeOrMalformedHostInputs() {
        String[] invalid = {
            null,
            "",
            "   ",
            "http://conflua.preflite.cn/remote/pair?instance=inst_9f2a8c",
            "http://example.com:9082",
            "https://user:pass@conflua.preflite.cn/remote/pair?instance=inst_9f2a8c",
            "https://conflua.preflite.cn/remote/pair?instance=bad!id",
            "https://conflua.preflite.cn/remote/pair?instance=ab",
            "https://conflua.preflite.cn/remote/pair?foo=bar",
            "https://conflua.preflite.cn/remote/pair?instance=abcd&instance=efgh",
            "https://conflua.preflite.cn/unknown/path",
            "https://conflua.preflite.cn/#frag",
            "http://192.168.1.20:9082/api",
            "http://192.168.1.20:9082/?instance=abcd",
            "javascript:alert(1)",
            "file:///etc/hosts"
        };
        for (String value : invalid) {
            assertNull(value, GateUrlPolicy.parseHostInput(value));
        }
    }
}
