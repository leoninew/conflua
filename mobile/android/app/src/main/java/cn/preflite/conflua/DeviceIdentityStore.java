package cn.preflite.conflua;

import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.KeyStore;
import java.security.PrivateKey;
import java.security.PublicKey;
import java.security.SecureRandom;
import java.security.Signature;
import java.security.UnrecoverableEntryException;
import java.security.cert.Certificate;
import java.security.spec.ECGenParameterSpec;
import java.util.Base64;
import java.util.Objects;
import java.util.regex.Pattern;

/**
 * Origin-independent Android device cryptographic identity backed by app-private
 * SharedPreferences (for stable deviceId) and Android Keystore (ECDSA P-256).
 *
 * Strictly domain-separated: never exposes raw private keys or arbitrary byte signing.
 */
final class DeviceIdentityStore {

    static final String KEY_ALGORITHM = "ecdsa-p256";
    static final String KEYSTORE_PROVIDER = "AndroidKeyStore";
    static final String KEY_ALIAS = "conflua_device_identity_p256";
    static final String EC_CURVE_NAME = "secp256r1";
    static final String SIGNATURE_ALGORITHM = "SHA256withECDSA";
    static final String PAIR_DOMAIN = "conflua-device-pair-v1";
    static final String AUTH_DOMAIN = "conflua-device-auth-v1";

    private static final String PREF_KEY_DEVICE_ID = "device_identity_id";
    private static final String DEVICE_ID_PREFIX = "and-";
    private static final int DEVICE_ID_RANDOM_BYTES = 8; // 16 lowercase hex characters
    private static final int MAX_FIELD_LENGTH = 256;
    private static final int MAX_SERVER_DEVICE_ID_LENGTH = 128;
    private static final int MAX_ISSUED_AT_LENGTH = 64;
    private static final Pattern DEVICE_ID_PATTERN = Pattern.compile("^[a-zA-Z0-9_-]{4,64}$");
    private static final char[] HEX_DIGITS = "0123456789abcdef".toCharArray();

    interface IdStore {
        String getString(String key, String fallback);

        void putString(String key, String value);
    }

    interface KeyProvider {
        KeyPair getOrCreateKeyPair() throws GeneralSecurityException, IOException;
    }

    interface WarningLogger {
        void warn(String message);
    }

    static final class Identity {
        final String deviceId;
        final String keyAlgorithm;
        final String publicKey;

        Identity(String deviceId, String keyAlgorithm, String publicKey) {
            this.deviceId = deviceId;
            this.keyAlgorithm = keyAlgorithm;
            this.publicKey = publicKey;
        }

        String toJson() {
            return "{\"deviceId\":" + SimpleJson.quote(deviceId)
                + ",\"keyAlgorithm\":" + SimpleJson.quote(keyAlgorithm)
                + ",\"publicKey\":" + SimpleJson.quote(publicKey) + "}";
        }
    }

    static final class PairingProof {
        final String deviceId;
        final String keyAlgorithm;
        final String publicKey;
        final String issuedAt;
        final String signature;

        PairingProof(
            String deviceId,
            String keyAlgorithm,
            String publicKey,
            String issuedAt,
            String signature
        ) {
            this.deviceId = deviceId;
            this.keyAlgorithm = keyAlgorithm;
            this.publicKey = publicKey;
            this.issuedAt = issuedAt;
            this.signature = signature;
        }

        String toJson() {
            return "{\"deviceId\":" + SimpleJson.quote(deviceId)
                + ",\"keyAlgorithm\":" + SimpleJson.quote(keyAlgorithm)
                + ",\"publicKey\":" + SimpleJson.quote(publicKey)
                + ",\"issuedAt\":" + SimpleJson.quote(issuedAt)
                + ",\"signature\":" + SimpleJson.quote(signature) + "}";
        }
    }

    static final class AuthChallengeSignature {
        final String deviceId;
        final String signature;

        AuthChallengeSignature(String deviceId, String signature) {
            this.deviceId = deviceId;
            this.signature = signature;
        }

        String toJson() {
            return "{\"deviceId\":" + SimpleJson.quote(deviceId)
                + ",\"signature\":" + SimpleJson.quote(signature) + "}";
        }
    }

    private final IdStore idStore;
    private final KeyProvider keyProvider;
    private final SecureRandom secureRandom;
    private String cachedDeviceId;
    private KeyPair cachedKeyPair;
    private String cachedPublicKeyBase64Url;

    DeviceIdentityStore(SharedPreferences preferences) {
        this(
            new SharedPreferencesIdStore(Objects.requireNonNull(preferences, "preferences")),
            new AndroidKeyStoreKeyProvider(KEY_ALIAS)
        );
    }

    DeviceIdentityStore(IdStore idStore, KeyProvider keyProvider) {
        this(idStore, keyProvider, new SecureRandom());
    }

    DeviceIdentityStore(IdStore idStore, KeyProvider keyProvider, SecureRandom secureRandom) {
        this.idStore = Objects.requireNonNull(idStore, "idStore");
        this.keyProvider = Objects.requireNonNull(keyProvider, "keyProvider");
        this.secureRandom = Objects.requireNonNull(secureRandom, "secureRandom");
    }

    synchronized Identity getIdentity() throws GeneralSecurityException, IOException {
        String deviceId = ensureDeviceId();
        String publicKey = ensurePublicKeyBase64Url();
        return new Identity(deviceId, KEY_ALGORITHM, publicKey);
    }

    synchronized PairingProof signPairingProof(
        String targetServerDeviceId,
        String accessMode,
        String issuedAt
    ) throws GeneralSecurityException, IOException {
        String validMode = validateAccessMode(accessMode);
        String validTargetServerDeviceId = validatePairingTargetServerDeviceId(targetServerDeviceId, validMode);
        String validIssuedAt = validateRequiredField("issuedAt", issuedAt, MAX_ISSUED_AT_LENGTH);

        String deviceId = ensureDeviceId();
        String publicKey = ensurePublicKeyBase64Url();
        String canonicalPayload = buildPairingProofPayload(
            validTargetServerDeviceId,
            validMode,
            deviceId,
            validIssuedAt
        );
        String signature = encodeBase64Url(signUtf8(canonicalPayload));
        return new PairingProof(deviceId, KEY_ALGORITHM, publicKey, validIssuedAt, signature);
    }

    synchronized AuthChallengeSignature signAuthChallenge(
        String challengeId,
        String nonce,
        String targetServerDeviceId,
        String accessMode
    ) throws GeneralSecurityException, IOException {
        String validChallengeId = validateRequiredField("challengeId", challengeId, MAX_FIELD_LENGTH);
        String validNonce = validateRequiredField("nonce", nonce, MAX_FIELD_LENGTH);
        String validTargetServerDeviceId = validateRequiredField(
            "targetServerDeviceId",
            targetServerDeviceId,
            MAX_SERVER_DEVICE_ID_LENGTH
        );
        String validMode = validateAccessMode(accessMode);

        String deviceId = ensureDeviceId();
        String canonicalPayload = buildAuthChallengePayload(
            validChallengeId,
            validNonce,
            validTargetServerDeviceId,
            validMode,
            deviceId
        );
        String signature = encodeBase64Url(signUtf8(canonicalPayload));
        return new AuthChallengeSignature(deviceId, signature);
    }

    String getIdentityJsonSafe(WarningLogger logger) {
        try {
            return getIdentity().toJson();
        } catch (GeneralSecurityException | IOException | RuntimeException error) {
            logWarning(logger, "getDeviceIdentity failed: " + error.getClass().getSimpleName());
            return "";
        }
    }

    String signPairingProofJsonSafe(
        String targetServerDeviceId,
        String accessMode,
        String issuedAt,
        WarningLogger logger
    ) {
        try {
            return signPairingProof(targetServerDeviceId, accessMode, issuedAt).toJson();
        } catch (IllegalArgumentException error) {
            logWarning(logger, "signDevicePairingProof rejected: " + error.getMessage());
            return "";
        } catch (GeneralSecurityException | IOException | RuntimeException error) {
            logWarning(logger, "signDevicePairingProof failed: " + error.getClass().getSimpleName());
            return "";
        }
    }

    String signAuthChallengeJsonSafe(
        String challengeId,
        String nonce,
        String targetServerDeviceId,
        String accessMode,
        WarningLogger logger
    ) {
        try {
            return signAuthChallenge(challengeId, nonce, targetServerDeviceId, accessMode).toJson();
        } catch (IllegalArgumentException error) {
            logWarning(logger, "signDeviceAuthChallenge rejected: " + error.getMessage());
            return "";
        } catch (GeneralSecurityException | IOException | RuntimeException error) {
            logWarning(logger, "signDeviceAuthChallenge failed: " + error.getClass().getSimpleName());
            return "";
        }
    }

    static String buildPairingProofPayload(
        String targetServerDeviceId,
        String accessMode,
        String deviceId,
        String issuedAt
    ) {
        return PAIR_DOMAIN + "\n"
            + targetServerDeviceId + "\n"
            + accessMode + "\n"
            + deviceId + "\n"
            + issuedAt;
    }

    static String buildAuthChallengePayload(
        String challengeId,
        String nonce,
        String targetServerDeviceId,
        String accessMode,
        String deviceId
    ) {
        return AUTH_DOMAIN + "\n"
            + challengeId + "\n"
            + nonce + "\n"
            + targetServerDeviceId + "\n"
            + accessMode + "\n"
            + deviceId;
    }

    static boolean isValidDeviceId(String value) {
        return value != null && DEVICE_ID_PATTERN.matcher(value).matches();
    }

    private String ensureDeviceId() {
        if (cachedDeviceId != null) {
            return cachedDeviceId;
        }
        String stored = idStore.getString(PREF_KEY_DEVICE_ID, null);
        if (isValidDeviceId(stored)) {
            cachedDeviceId = stored;
            return cachedDeviceId;
        }
        String generated = generateDeviceId();
        idStore.putString(PREF_KEY_DEVICE_ID, generated);
        cachedDeviceId = generated;
        return cachedDeviceId;
    }

    private String generateDeviceId() {
        byte[] randomBytes = new byte[DEVICE_ID_RANDOM_BYTES];
        secureRandom.nextBytes(randomBytes);
        char[] hex = new char[randomBytes.length * 2];
        for (int index = 0; index < randomBytes.length; index++) {
            int value = randomBytes[index] & 0xFF;
            hex[index * 2] = HEX_DIGITS[value >>> 4];
            hex[index * 2 + 1] = HEX_DIGITS[value & 0x0F];
        }
        return DEVICE_ID_PREFIX + new String(hex);
    }

    private KeyPair ensureKeyPair() throws GeneralSecurityException, IOException {
        if (cachedKeyPair != null) {
            return cachedKeyPair;
        }
        KeyPair pair = keyProvider.getOrCreateKeyPair();
        if (pair == null || pair.getPublic() == null || pair.getPrivate() == null) {
            throw new GeneralSecurityException("Device key pair unavailable");
        }
        byte[] encodedPublicKey = pair.getPublic().getEncoded();
        if (encodedPublicKey == null || encodedPublicKey.length == 0) {
            throw new GeneralSecurityException("Device public key encoding unavailable");
        }
        cachedKeyPair = pair;
        cachedPublicKeyBase64Url = encodeBase64Url(encodedPublicKey);
        return cachedKeyPair;
    }

    private String ensurePublicKeyBase64Url() throws GeneralSecurityException, IOException {
        ensureKeyPair();
        return cachedPublicKeyBase64Url;
    }

    private byte[] signUtf8(String canonicalPayload) throws GeneralSecurityException, IOException {
        KeyPair keyPair = ensureKeyPair();
        Signature signer = Signature.getInstance(SIGNATURE_ALGORITHM);
        signer.initSign(keyPair.getPrivate());
        signer.update(canonicalPayload.getBytes(StandardCharsets.UTF_8));
        return signer.sign();
    }

    private static String validateAccessMode(String accessMode) {
        if ("lan".equals(accessMode) || "gate".equals(accessMode)) {
            return accessMode;
        }
        throw new IllegalArgumentException("accessMode must be 'lan' or 'gate'");
    }

    private static String validatePairingTargetServerDeviceId(String targetServerDeviceId, String accessMode) {
        if ("lan".equals(accessMode) && (targetServerDeviceId == null || targetServerDeviceId.isEmpty())) {
            return "";
        }
        return validateRequiredField("targetServerDeviceId", targetServerDeviceId, MAX_SERVER_DEVICE_ID_LENGTH);
    }

    private static String validateRequiredField(String fieldName, String value, int maxLength) {
        if (value == null || value.isEmpty()) {
            throw new IllegalArgumentException(fieldName + " is required");
        }
        if (value.length() > maxLength) {
            throw new IllegalArgumentException(fieldName + " exceeds max length");
        }
        for (int index = 0; index < value.length(); index++) {
            char ch = value.charAt(index);
            if (ch <= 0x20 || ch == 0x7F) {
                throw new IllegalArgumentException(fieldName + " contains forbidden characters");
            }
        }
        return value;
    }

    private static String encodeBase64Url(byte[] bytes) {
        return Base64.getUrlEncoder().withoutPadding().encodeToString(bytes);
    }

    private static void logWarning(WarningLogger logger, String message) {
        if (logger != null) {
            logger.warn(message);
        }
    }

    private static final class SharedPreferencesIdStore implements IdStore {
        private final SharedPreferences preferences;

        SharedPreferencesIdStore(SharedPreferences preferences) {
            this.preferences = preferences;
        }

        @Override
        public String getString(String key, String fallback) {
            return preferences.getString(key, fallback);
        }

        @Override
        public void putString(String key, String value) {
            preferences.edit().putString(key, value).apply();
        }
    }

    static final class AndroidKeyStoreKeyProvider implements KeyProvider {
        private final String alias;

        AndroidKeyStoreKeyProvider(String alias) {
            this.alias = alias;
        }

        @Override
        public KeyPair getOrCreateKeyPair() throws GeneralSecurityException, IOException {
            KeyStore keyStore = KeyStore.getInstance(KEYSTORE_PROVIDER);
            keyStore.load(null);
            if (keyStore.containsAlias(alias)) {
                try {
                    KeyStore.Entry entry = keyStore.getEntry(alias, null);
                    if (entry instanceof KeyStore.PrivateKeyEntry privateKeyEntry) {
                        PrivateKey privateKey = privateKeyEntry.getPrivateKey();
                        Certificate certificate = privateKeyEntry.getCertificate();
                        PublicKey publicKey = certificate != null ? certificate.getPublicKey() : null;
                        if (privateKey != null
                            && publicKey != null
                            && isEcAlgorithm(publicKey.getAlgorithm())) {
                            return new KeyPair(publicKey, privateKey);
                        }
                    }
                } catch (UnrecoverableEntryException ignored) {
                    // Replace unrecoverable/corrupted keystore entry below.
                }
                keyStore.deleteEntry(alias);
            }
            KeyGenParameterSpec spec = new KeyGenParameterSpec.Builder(
                alias,
                KeyProperties.PURPOSE_SIGN
            )
                .setAlgorithmParameterSpec(new ECGenParameterSpec(EC_CURVE_NAME))
                .setDigests(KeyProperties.DIGEST_SHA256)
                .build();
            KeyPairGenerator generator = KeyPairGenerator.getInstance(
                KeyProperties.KEY_ALGORITHM_EC,
                KEYSTORE_PROVIDER
            );
            generator.initialize(spec);
            return generator.generateKeyPair();
        }

        private static boolean isEcAlgorithm(String algorithm) {
            return KeyProperties.KEY_ALGORITHM_EC.equalsIgnoreCase(algorithm)
                || "ECDSA".equalsIgnoreCase(algorithm);
        }
    }
}
