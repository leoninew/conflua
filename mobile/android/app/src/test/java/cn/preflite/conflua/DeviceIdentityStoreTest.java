package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import java.io.IOException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.KeyFactory;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.PublicKey;
import java.security.Signature;
import java.security.interfaces.ECPublicKey;
import java.security.spec.ECGenParameterSpec;
import java.security.spec.X509EncodedKeySpec;
import java.util.ArrayList;
import java.util.Base64;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.junit.Test;

public final class DeviceIdentityStoreTest {

    private static final class MemoryIdStore implements DeviceIdentityStore.IdStore {
        final Map<String, String> values = new HashMap<>();

        @Override
        public String getString(String key, String fallback) {
            return values.getOrDefault(key, fallback);
        }

        @Override
        public void putString(String key, String value) {
            values.put(key, value);
        }
    }

    private static final class InMemoryEcKeyProvider implements DeviceIdentityStore.KeyProvider {
        private KeyPair persisted;
        int generateCalls = 0;

        @Override
        public KeyPair getOrCreateKeyPair() throws GeneralSecurityException {
            if (persisted == null) {
                KeyPairGenerator generator = KeyPairGenerator.getInstance("EC");
                generator.initialize(new ECGenParameterSpec(DeviceIdentityStore.EC_CURVE_NAME));
                persisted = generator.generateKeyPair();
                generateCalls++;
            }
            return persisted;
        }
    }

    private static boolean verifySignature(
        String publicKeyBase64Url,
        String canonicalPayload,
        String signatureBase64Url
    ) throws GeneralSecurityException {
        byte[] spkiDer = Base64.getUrlDecoder().decode(publicKeyBase64Url);
        byte[] sigDer = Base64.getUrlDecoder().decode(signatureBase64Url);
        PublicKey publicKey = KeyFactory.getInstance("EC")
            .generatePublic(new X509EncodedKeySpec(spkiDer));
        Signature verifier = Signature.getInstance(DeviceIdentityStore.SIGNATURE_ALGORITHM);
        verifier.initVerify(publicKey);
        verifier.update(canonicalPayload.getBytes(StandardCharsets.UTF_8));
        return verifier.verify(sigDer);
    }

    private static void assertUnpaddedBase64Url(String value) {
        assertNotNull(value);
        assertFalse(value.isEmpty());
        assertFalse(value.contains("+"));
        assertFalse(value.contains("/"));
        assertFalse(value.contains("="));
    }

    @Test
    public void persistsStableDeviceIdAndEcP256KeyPairAcrossReloads() throws Exception {
        MemoryIdStore idStore = new MemoryIdStore();
        InMemoryEcKeyProvider keyProvider = new InMemoryEcKeyProvider();

        DeviceIdentityStore first = new DeviceIdentityStore(idStore, keyProvider);
        DeviceIdentityStore.Identity id1 = first.getIdentity();
        DeviceIdentityStore.Identity id2 = first.getIdentity();

        assertEquals(id1.deviceId, id2.deviceId);
        assertEquals(id1.publicKey, id2.publicKey);
        assertEquals("ecdsa-p256", id1.keyAlgorithm);
        assertTrue(id1.deviceId.matches("^and-[0-9a-f]{16}$"));
        assertTrue(DeviceIdentityStore.isValidDeviceId(id1.deviceId));
        assertUnpaddedBase64Url(id1.publicKey);

        byte[] spkiDer = Base64.getUrlDecoder().decode(id1.publicKey);
        PublicKey decoded = KeyFactory.getInstance("EC").generatePublic(new X509EncodedKeySpec(spkiDer));
        assertTrue(decoded instanceof ECPublicKey);
        assertEquals(256, ((ECPublicKey) decoded).getParams().getOrder().bitLength());

        // Reloading a new store instance against the same storage must return the exact same identity.
        DeviceIdentityStore reloaded = new DeviceIdentityStore(idStore, keyProvider);
        DeviceIdentityStore.Identity id3 = reloaded.getIdentity();
        assertEquals(id1.deviceId, id3.deviceId);
        assertEquals(id1.publicKey, id3.publicKey);
        assertEquals(1, keyProvider.generateCalls);

        // Corrupted persisted deviceId is automatically replaced with a valid generated ID.
        idStore.values.put("device_identity_id", "invalid id!\n");
        DeviceIdentityStore repaired = new DeviceIdentityStore(idStore, keyProvider);
        DeviceIdentityStore.Identity repairedId = repaired.getIdentity();
        assertTrue(repairedId.deviceId.matches("^and-[0-9a-f]{16}$"));
        assertEquals(repairedId.deviceId, idStore.values.get("device_identity_id"));
    }

    @Test
    public void signsAndVerifiesPairingProofForGateAndLan() throws Exception {
        DeviceIdentityStore store = new DeviceIdentityStore(
            new MemoryIdStore(),
            new InMemoryEcKeyProvider()
        );
        String issuedAt = "2026-12-12T11:45:00Z";

        DeviceIdentityStore.PairingProof gateProof = store.signPairingProof("desk-01", "gate", issuedAt);
        assertEquals("ecdsa-p256", gateProof.keyAlgorithm);
        assertEquals(issuedAt, gateProof.issuedAt);
        assertUnpaddedBase64Url(gateProof.publicKey);
        assertUnpaddedBase64Url(gateProof.signature);

        String expectedGatePayload =
            "conflua-device-pair-v1\ndesk-01\ngate\n" + gateProof.deviceId + "\n" + issuedAt;
        assertTrue(verifySignature(gateProof.publicKey, expectedGatePayload, gateProof.signature));

        Map<String, Object> gateJson = SimpleJson.parseObject(gateProof.toJson());
        assertNotNull(gateJson);
        assertEquals(5, gateJson.size());
        assertEquals(gateProof.deviceId, gateJson.get("deviceId"));
        assertEquals("ecdsa-p256", gateJson.get("keyAlgorithm"));
        assertEquals(gateProof.publicKey, gateJson.get("publicKey"));
        assertEquals(issuedAt, gateJson.get("issuedAt"));
        assertEquals(gateProof.signature, gateJson.get("signature"));

        // LAN pairing allows empty or null targetServerDeviceId when target serverDeviceId is not yet known.
        DeviceIdentityStore.PairingProof lanEmptyProof = store.signPairingProof("", "lan", issuedAt);
        String expectedLanEmptyPayload =
            "conflua-device-pair-v1\n\nlan\n" + lanEmptyProof.deviceId + "\n" + issuedAt;
        assertTrue(verifySignature(lanEmptyProof.publicKey, expectedLanEmptyPayload, lanEmptyProof.signature));

        DeviceIdentityStore.PairingProof lanNullProof = store.signPairingProof(null, "lan", issuedAt);
        assertTrue(verifySignature(lanNullProof.publicKey, expectedLanEmptyPayload, lanNullProof.signature));

        // LAN pairing with known targetServerDeviceId binds that exact targetServerDeviceId.
        DeviceIdentityStore.PairingProof lanNamedProof = store.signPairingProof("desk-01", "lan", issuedAt);
        String expectedLanNamedPayload =
            "conflua-device-pair-v1\ndesk-01\nlan\n" + lanNamedProof.deviceId + "\n" + issuedAt;
        assertTrue(verifySignature(lanNamedProof.publicKey, expectedLanNamedPayload, lanNamedProof.signature));
    }

    @Test
    public void signsAndVerifiesAuthChallengeForLanAndGate() throws Exception {
        DeviceIdentityStore store = new DeviceIdentityStore(
            new MemoryIdStore(),
            new InMemoryEcKeyProvider()
        );
        DeviceIdentityStore.Identity identity = store.getIdentity();

        DeviceIdentityStore.AuthChallengeSignature gateSig = store.signAuthChallenge(
            "chl_gate_001",
            "nonce-base64url-001",
            "desk-01",
            "gate"
        );
        assertEquals(identity.deviceId, gateSig.deviceId);
        assertUnpaddedBase64Url(gateSig.signature);

        String expectedGatePayload =
            "conflua-device-auth-v1\nchl_gate_001\nnonce-base64url-001\ndesk-01\ngate\n"
                + identity.deviceId;
        assertTrue(verifySignature(identity.publicKey, expectedGatePayload, gateSig.signature));

        Map<String, Object> gateJson = SimpleJson.parseObject(gateSig.toJson());
        assertNotNull(gateJson);
        assertEquals(2, gateJson.size());
        assertEquals(identity.deviceId, gateJson.get("deviceId"));
        assertEquals(gateSig.signature, gateJson.get("signature"));

        DeviceIdentityStore.AuthChallengeSignature lanSig = store.signAuthChallenge(
            "chl_lan_002",
            "nonce-base64url-002",
            "desk-01",
            "lan"
        );
        String expectedLanPayload =
            "conflua-device-auth-v1\nchl_lan_002\nnonce-base64url-002\ndesk-01\nlan\n"
                + identity.deviceId;
        assertTrue(verifySignature(identity.publicKey, expectedLanPayload, lanSig.signature));
    }

    @Test
    public void enforcesDomainSeparationAndExposesNoArbitraryByteSigningMethod() throws Exception {
        DeviceIdentityStore store = new DeviceIdentityStore(
            new MemoryIdStore(),
            new InMemoryEcKeyProvider()
        );
        DeviceIdentityStore.Identity identity = store.getIdentity();
        String issuedAt = "2026-12-12T11:45:00Z";

        DeviceIdentityStore.PairingProof pairProof = store.signPairingProof("desk-01", "lan", issuedAt);
        DeviceIdentityStore.AuthChallengeSignature authSig = store.signAuthChallenge(
            "chl_001",
            "nonce_001",
            "desk-01",
            "lan"
        );

        // Pairing proof signature must fail verification under auth domain or altered channel/target.
        String authPayload = DeviceIdentityStore.buildAuthChallengePayload(
            "chl_001", "nonce_001", "desk-01", "lan", identity.deviceId
        );
        assertFalse(verifySignature(identity.publicKey, authPayload, pairProof.signature));
        assertFalse(verifySignature(
            identity.publicKey,
            DeviceIdentityStore.buildPairingProofPayload("desk-01", "gate", identity.deviceId, issuedAt),
            pairProof.signature
        ));
        assertFalse(verifySignature(
            identity.publicKey,
            DeviceIdentityStore.buildPairingProofPayload("desk-02", "lan", identity.deviceId, issuedAt),
            pairProof.signature
        ));

        // Auth challenge signature must fail verification under pairing domain or altered channel/nonce.
        String pairPayload = DeviceIdentityStore.buildPairingProofPayload(
            "desk-01", "lan", identity.deviceId, issuedAt
        );
        assertFalse(verifySignature(identity.publicKey, pairPayload, authSig.signature));
        assertFalse(verifySignature(
            identity.publicKey,
            DeviceIdentityStore.buildAuthChallengePayload(
                "chl_001", "nonce_001", "desk-01", "gate", identity.deviceId
            ),
            authSig.signature
        ));
        assertFalse(verifySignature(
            identity.publicKey,
            DeviceIdentityStore.buildAuthChallengePayload(
                "chl_001", "nonce_002", "desk-01", "lan", identity.deviceId
            ),
            authSig.signature
        ));

        // Ensure no non-private method accepts arbitrary byte[] payloads for signing.
        for (Method method : DeviceIdentityStore.class.getDeclaredMethods()) {
            if (Modifier.isPrivate(method.getModifiers())) {
                continue;
            }
            for (Class<?> paramType : method.getParameterTypes()) {
                assertFalse(
                    "Non-private method must not accept arbitrary byte[]: " + method.getName(),
                    paramType == byte[].class
                );
            }
        }
    }

    @Test
    public void rejectsInvalidArgumentsAndCanonicalInjectionAttempts() {
        DeviceIdentityStore store = new DeviceIdentityStore(
            new MemoryIdStore(),
            new InMemoryEcKeyProvider()
        );
        String issuedAt = "2026-12-12T11:45:00Z";

        // Pairing proof rejections
        assertThrows(IllegalArgumentException.class, () -> store.signPairingProof("", "gate", issuedAt));
        assertThrows(IllegalArgumentException.class, () -> store.signPairingProof(null, "gate", issuedAt));
        assertThrows(IllegalArgumentException.class, () -> store.signPairingProof("   ", "gate", issuedAt));
        assertThrows(IllegalArgumentException.class, () -> store.signPairingProof("   ", "lan", issuedAt));
        assertThrows(IllegalArgumentException.class, () -> store.signPairingProof("desk-01", "ws", issuedAt));
        assertThrows(IllegalArgumentException.class, () -> store.signPairingProof("desk-01", "LAN", issuedAt));
        assertThrows(IllegalArgumentException.class, () -> store.signPairingProof("desk-01", null, issuedAt));
        assertThrows(IllegalArgumentException.class, () -> store.signPairingProof("desk-01", "lan", ""));
        assertThrows(IllegalArgumentException.class, () -> store.signPairingProof("desk-01", "lan", null));
        assertThrows(
            IllegalArgumentException.class,
            () -> store.signPairingProof("desk-01\nlan", "gate", issuedAt)
        );
        assertThrows(
            IllegalArgumentException.class,
            () -> store.signPairingProof("desk-01", "lan", issuedAt + "\nforged")
        );

        // Auth challenge rejections
        assertThrows(
            IllegalArgumentException.class,
            () -> store.signAuthChallenge("", "nonce", "desk-01", "lan")
        );
        assertThrows(
            IllegalArgumentException.class,
            () -> store.signAuthChallenge(null, "nonce", "desk-01", "lan")
        );
        assertThrows(
            IllegalArgumentException.class,
            () -> store.signAuthChallenge("chl_1", "", "desk-01", "lan")
        );
        assertThrows(
            IllegalArgumentException.class,
            () -> store.signAuthChallenge("chl_1", "nonce", "", "lan")
        );
        assertThrows(
            IllegalArgumentException.class,
            () -> store.signAuthChallenge("chl_1", "nonce", "desk-01", "")
        );
        assertThrows(
            IllegalArgumentException.class,
            () -> store.signAuthChallenge("chl_1", "nonce", "desk-01", "GATE")
        );
        assertThrows(
            IllegalArgumentException.class,
            () -> store.signAuthChallenge("chl_1\nforged", "nonce", "desk-01", "gate")
        );
        assertThrows(
            IllegalArgumentException.class,
            () -> store.signAuthChallenge("chl_1", "nonce\r\n", "desk-01", "gate")
        );
    }

    @Test
    public void safeBridgeMethodsReturnJsonOrEmptyStringWithoutThrowing() {
        List<String> warnings = new ArrayList<>();
        DeviceIdentityStore store = new DeviceIdentityStore(
            new MemoryIdStore(),
            new InMemoryEcKeyProvider()
        );

        String idJson = store.getIdentityJsonSafe(warnings::add);
        Map<String, Object> parsedId = SimpleJson.parseObject(idJson);
        assertNotNull(parsedId);
        assertEquals(3, parsedId.size());
        assertEquals("ecdsa-p256", parsedId.get("keyAlgorithm"));
        assertTrue(warnings.isEmpty());

        String pairJson = store.signPairingProofJsonSafe(
            "desk-01", "gate", "2026-12-12T11:45:00Z", warnings::add
        );
        Map<String, Object> parsedPair = SimpleJson.parseObject(pairJson);
        assertNotNull(parsedPair);
        assertEquals(5, parsedPair.size());
        assertTrue(warnings.isEmpty());

        String authJson = store.signAuthChallengeJsonSafe(
            "chl_1", "secret_nonce_should_not_log", "desk-01", "gate", warnings::add
        );
        Map<String, Object> parsedAuth = SimpleJson.parseObject(authJson);
        assertNotNull(parsedAuth);
        assertEquals(2, parsedAuth.size());
        assertTrue(warnings.isEmpty());

        // Invalid parameters return empty string and record safe warning without leaking secret nonce.
        assertEquals("", store.signPairingProofJsonSafe("", "gate", "2026-12-12T11:45:00Z", warnings::add));
        assertEquals(
            "",
            store.signAuthChallengeJsonSafe(
                "chl_1", "secret_nonce_should_not_log", "desk-01", "invalid", warnings::add
            )
        );
        assertEquals(2, warnings.size());
        for (String warning : warnings) {
            assertFalse(warning.contains("secret_nonce_should_not_log"));
        }

        // Failing KeyProvider returns empty string safely instead of throwing.
        DeviceIdentityStore brokenStore = new DeviceIdentityStore(
            new MemoryIdStore(),
            () -> {
                throw new IOException("keystore unavailable");
            }
        );
        warnings.clear();
        assertEquals("", brokenStore.getIdentityJsonSafe(warnings::add));
        assertEquals("", brokenStore.signPairingProofJsonSafe("desk-01", "lan", "2026-12-12T11:45:00Z", warnings::add));
        assertEquals("", brokenStore.signAuthChallengeJsonSafe("chl_1", "nonce_1", "desk-01", "lan", warnings::add));
        assertEquals(3, warnings.size());
    }
}
