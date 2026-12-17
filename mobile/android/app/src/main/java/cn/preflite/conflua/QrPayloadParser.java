package cn.preflite.conflua;

import com.google.zxing.BarcodeFormat;
import com.google.zxing.BinaryBitmap;
import com.google.zxing.ChecksumException;
import com.google.zxing.DecodeHintType;
import com.google.zxing.FormatException;
import com.google.zxing.LuminanceSource;
import com.google.zxing.NotFoundException;
import com.google.zxing.PlanarYUVLuminanceSource;
import com.google.zxing.RGBLuminanceSource;
import com.google.zxing.Result;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;
import java.util.Collections;
import java.util.EnumMap;
import java.util.Map;

final class QrPayloadParser {

    static final int MAX_PAYLOAD_LENGTH = 512;

    static final class ParseResult {
        final boolean ok;
        final String normalizedAddress;
        final String mode;
        final String origin;
        final String serverDeviceId;
        final String errorCode;

        private ParseResult(
            boolean ok,
            String normalizedAddress,
            String mode,
            String origin,
            String serverDeviceId,
            String errorCode
        ) {
            this.ok = ok;
            this.normalizedAddress = normalizedAddress;
            this.mode = mode;
            this.origin = origin;
            this.serverDeviceId = serverDeviceId;
            this.errorCode = errorCode;
        }

        static ParseResult success(
            String normalizedAddress,
            String mode,
            String origin,
            String serverDeviceId
        ) {
            return new ParseResult(true, normalizedAddress, mode, origin, serverDeviceId, "");
        }

        static ParseResult failure(String errorCode) {
            return new ParseResult(false, "", "", "", "", errorCode);
        }
    }

    private QrPayloadParser() {}

    static ParseResult parseScannedPayload(String rawPayload) {
        if (rawPayload == null) {
            return ParseResult.failure("empty_payload");
        }
        if (containsControlCharacters(rawPayload)) {
            return ParseResult.failure("control_characters");
        }
        String trimmed = rawPayload.trim();
        if (trimmed.isEmpty()) {
            return ParseResult.failure("empty_payload");
        }
        if (trimmed.length() > MAX_PAYLOAD_LENGTH) {
            return ParseResult.failure("payload_too_long");
        }
        GateUrlPolicy.ParsedDeviceAddress parsed = GateUrlPolicy.parseDeviceAddress(trimmed);
        if (parsed == null) {
            String errorCode = GateUrlPolicy.isPureHttpsOrigin(trimmed)
                ? "missing_server_device_id"
                : "invalid_device_address";
            return ParseResult.failure(errorCode);
        }
        String normalizedAddress = "gate".equals(parsed.mode)
            ? parsed.origin + "/remote/pair?device=" + parsed.serverDeviceId
            : parsed.origin;
        return ParseResult.success(
            normalizedAddress,
            parsed.mode,
            parsed.origin,
            parsed.serverDeviceId
        );
    }

    static String decodeLuminanceQr(byte[] yPlane, int width, int height) {
        if (yPlane == null || width <= 0 || height <= 0) {
            return null;
        }
        long expectedLength = (long) width * (long) height;
        if (expectedLength > yPlane.length) {
            return null;
        }
        PlanarYUVLuminanceSource source = new PlanarYUVLuminanceSource(
            yPlane,
            width,
            height,
            0,
            0,
            width,
            height,
            false
        );
        return decodeLuminanceSource(source);
    }

    static String decodeRgbQr(int[] pixels, int width, int height) {
        if (pixels == null || width <= 0 || height <= 0) {
            return null;
        }
        long expectedLength = (long) width * (long) height;
        if (expectedLength > pixels.length) {
            return null;
        }
        RGBLuminanceSource source = new RGBLuminanceSource(width, height, pixels);
        return decodeLuminanceSource(source);
    }

    private static String decodeLuminanceSource(LuminanceSource source) {
        Map<DecodeHintType, Object> hints = new EnumMap<>(DecodeHintType.class);
        hints.put(DecodeHintType.POSSIBLE_FORMATS, Collections.singletonList(BarcodeFormat.QR_CODE));
        hints.put(DecodeHintType.CHARACTER_SET, "UTF-8");
        hints.put(DecodeHintType.TRY_HARDER, Boolean.TRUE);
        BinaryBitmap bitmap = new BinaryBitmap(new HybridBinarizer(source));
        QRCodeReader reader = new QRCodeReader();
        try {
            Result result = reader.decode(bitmap, hints);
            return result != null ? result.getText() : null;
        } catch (NotFoundException | ChecksumException | FormatException | RuntimeException ignored) {
            return null;
        }
    }

    private static boolean containsControlCharacters(String value) {
        for (int i = 0; i < value.length(); i++) {
            char ch = value.charAt(i);
            if (ch < 0x20 || ch == 0x7F) {
                return true;
            }
        }
        return false;
    }
}
