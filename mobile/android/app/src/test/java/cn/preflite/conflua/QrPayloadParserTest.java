package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import com.google.zxing.BarcodeFormat;
import com.google.zxing.EncodeHintType;
import com.google.zxing.WriterException;
import com.google.zxing.common.BitMatrix;
import com.google.zxing.qrcode.QRCodeWriter;
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel;
import java.util.EnumMap;
import java.util.Map;
import org.junit.Test;

public final class QrPayloadParserTest {

    @Test
    public void parsesValidLanAndGateQrPayloads() {
        QrPayloadParser.ParseResult lan = QrPayloadParser.parseScannedPayload(
            "http://192.168.1.20:9082/static/"
        );
        assertTrue(lan.ok);
        assertEquals("lan", lan.mode);
        assertEquals("http://192.168.1.20:9082", lan.origin);
        assertEquals("", lan.serverDeviceId);
        assertEquals("http://192.168.1.20:9082", lan.normalizedAddress);

        QrPayloadParser.ParseResult lanHttps = QrPayloadParser.parseScannedPayload(
            "https://studio.local:8443/"
        );
        assertTrue(lanHttps.ok);
        assertEquals("lan", lanHttps.mode);
        assertEquals("https://studio.local:8443", lanHttps.normalizedAddress);

        QrPayloadParser.ParseResult gateRoot = QrPayloadParser.parseScannedPayload(
            "https://conflua.preflite.cn/?device=Work_01"
        );
        assertTrue(gateRoot.ok);
        assertEquals("gate", gateRoot.mode);
        assertEquals("https://conflua.preflite.cn", gateRoot.origin);
        assertEquals("Work_01", gateRoot.serverDeviceId);
        assertEquals("https://conflua.preflite.cn/remote/pair?device=Work_01", gateRoot.normalizedAddress);

        QrPayloadParser.ParseResult gatePair = QrPayloadParser.parseScannedPayload(
            "  https://gate.example:8443/remote/pair/?device=dev_9f2a8c  "
        );
        assertTrue(gatePair.ok);
        assertEquals("gate", gatePair.mode);
        assertEquals("https://gate.example:8443", gatePair.origin);
        assertEquals("dev_9f2a8c", gatePair.serverDeviceId);
        assertEquals("https://gate.example:8443/remote/pair?device=dev_9f2a8c", gatePair.normalizedAddress);
    }

    @Test
    public void rejectsPureHttpsOriginsMissingServerDeviceId() {
        for (String raw : new String[] {
            "https://conflua.preflite.cn",
            "https://conflua.preflite.cn/",
            "https://conflua.preflite.cn/static/",
            "https://conflua.preflite.cn/remote/pair",
            "https://192.168.1.20:8443/remote/pair"
        }) {
            QrPayloadParser.ParseResult result = QrPayloadParser.parseScannedPayload(raw);
            assertFalse(raw, result.ok);
            assertEquals(raw, "missing_server_device_id", result.errorCode);
            assertEquals("", result.normalizedAddress);
        }
    }

    @Test
    public void rejectsControlCharactersEmptyAndOverlongPayloads() {
        for (String empty : new String[] { null, "", "   " }) {
            QrPayloadParser.ParseResult result = QrPayloadParser.parseScannedPayload(empty);
            assertFalse(result.ok);
            assertEquals("empty_payload", result.errorCode);
        }

        for (String withControl : new String[] {
            "http://192.168.1.20:9082\n",
            "https://conflua.preflite.cn/?device=Work_01\r\n",
            "http://192.168.1.20:9082\t",
            "http://192.168.1.20:9082\u0000",
            "http://192.168.1.20:9082\u007f"
        }) {
            QrPayloadParser.ParseResult result = QrPayloadParser.parseScannedPayload(withControl);
            assertFalse(withControl, result.ok);
            assertEquals("control_characters", result.errorCode);
        }

        StringBuilder tooLong = new StringBuilder("https://gate.example/remote/pair?device=");
        while (tooLong.length() <= QrPayloadParser.MAX_PAYLOAD_LENGTH) {
            tooLong.append('a');
        }
        QrPayloadParser.ParseResult overlong = QrPayloadParser.parseScannedPayload(tooLong.toString());
        assertFalse(overlong.ok);
        assertEquals("payload_too_long", overlong.errorCode);
    }

    @Test
    public void rejectsUnsafeSchemesCredentialsAndUnexpectedParameters() {
        for (String unsafe : new String[] {
            "javascript:alert(1)",
            "file:///etc/hosts",
            "intent://gate.example/remote/pair?device=Work_01",
            "data:text/html,<script>alert(1)</script>",
            "https://user:pass@conflua.preflite.cn/?device=Work_01",
            "https://conflua.preflite.cn/?device=Work_01&token=bypass",
            "https://conflua.preflite.cn/?device=Work_01#fragment",
            "https://conflua.preflite.cn/unknown?device=Work_01",
            "http://example.com:9082",
            "http://192.168.1.20:9082/?device=Work_01",
            "https://conflua.preflite.cn/?device=abc",
            "https://conflua.preflite.cn/?device=",
            "not a url at all"
        }) {
            QrPayloadParser.ParseResult result = QrPayloadParser.parseScannedPayload(unsafe);
            assertFalse(unsafe, result.ok);
            assertEquals(unsafe, "invalid_device_address", result.errorCode);
            assertEquals("", result.normalizedAddress);
        }
    }

    @Test
    public void decodesQrBitmapsViaRgbAndLuminanceEndToEnd() throws Exception {
        String[] validTargets = {
            "http://192.168.1.20:9082",
            "https://conflua.preflite.cn/remote/pair?device=Work_01"
        };
        for (String target : validTargets) {
            BitMatrix matrix = encodeQr(target, 240);
            int width = matrix.getWidth();
            int height = matrix.getHeight();

            int[] rgb = toRgbPixels(matrix);
            String rgbDecoded = QrPayloadParser.decodeRgbQr(rgb, width, height);
            assertEquals(target, rgbDecoded);
            QrPayloadParser.ParseResult rgbParsed = QrPayloadParser.parseScannedPayload(rgbDecoded);
            assertTrue(rgbParsed.ok);
            assertEquals(target, rgbParsed.normalizedAddress);

            byte[] yPlane = toLuminancePlane(matrix);
            String yDecoded = QrPayloadParser.decodeLuminanceQr(yPlane, width, height);
            assertEquals(target, yDecoded);
            QrPayloadParser.ParseResult yParsed = QrPayloadParser.parseScannedPayload(yDecoded);
            assertTrue(yParsed.ok);
            assertEquals(target, yParsed.normalizedAddress);
        }

        BitMatrix nonConfluaOrigin = encodeQr("https://example.com/", 200);
        String decodedOrigin = QrPayloadParser.decodeLuminanceQr(
            toLuminancePlane(nonConfluaOrigin),
            nonConfluaOrigin.getWidth(),
            nonConfluaOrigin.getHeight()
        );
        assertEquals("https://example.com/", decodedOrigin);
        QrPayloadParser.ParseResult rejectedHttps = QrPayloadParser.parseScannedPayload(decodedOrigin);
        assertFalse(rejectedHttps.ok);
        assertEquals("missing_server_device_id", rejectedHttps.errorCode);

        BitMatrix nonConfluaPath = encodeQr("https://example.com/hello", 200);
        String decodedPath = QrPayloadParser.decodeLuminanceQr(
            toLuminancePlane(nonConfluaPath),
            nonConfluaPath.getWidth(),
            nonConfluaPath.getHeight()
        );
        assertEquals("https://example.com/hello", decodedPath);
        QrPayloadParser.ParseResult rejectedPath = QrPayloadParser.parseScannedPayload(decodedPath);
        assertFalse(rejectedPath.ok);
        assertEquals("invalid_device_address", rejectedPath.errorCode);

        BitMatrix xssQr = encodeQr("javascript:alert(1)", 200);
        String decodedXss = QrPayloadParser.decodeRgbQr(
            toRgbPixels(xssQr),
            xssQr.getWidth(),
            xssQr.getHeight()
        );
        assertNotNull(decodedXss);
        QrPayloadParser.ParseResult rejectedXss = QrPayloadParser.parseScannedPayload(decodedXss);
        assertFalse(rejectedXss.ok);
        assertEquals("invalid_device_address", rejectedXss.errorCode);
    }

    @Test
    public void handlesInvalidDecodeInputsGracefully() {
        assertNull(QrPayloadParser.decodeLuminanceQr(null, 10, 10));
        assertNull(QrPayloadParser.decodeLuminanceQr(new byte[10], 0, 10));
        assertNull(QrPayloadParser.decodeLuminanceQr(new byte[10], 10, 10));
        assertNull(QrPayloadParser.decodeLuminanceQr(new byte[100], 10, 10));

        assertNull(QrPayloadParser.decodeRgbQr(null, 10, 10));
        assertNull(QrPayloadParser.decodeRgbQr(new int[10], 10, 0));
        assertNull(QrPayloadParser.decodeRgbQr(new int[10], 10, 10));
        assertNull(QrPayloadParser.decodeRgbQr(new int[100], 10, 10));
    }

    private static BitMatrix encodeQr(String content, int size) throws WriterException {
        Map<EncodeHintType, Object> hints = new EnumMap<>(EncodeHintType.class);
        hints.put(EncodeHintType.ERROR_CORRECTION, ErrorCorrectionLevel.M);
        hints.put(EncodeHintType.CHARACTER_SET, "UTF-8");
        hints.put(EncodeHintType.MARGIN, 4);
        return new QRCodeWriter().encode(content, BarcodeFormat.QR_CODE, size, size, hints);
    }

    private static int[] toRgbPixels(BitMatrix matrix) {
        int width = matrix.getWidth();
        int height = matrix.getHeight();
        int[] pixels = new int[width * height];
        for (int y = 0; y < height; y++) {
            int offset = y * width;
            for (int x = 0; x < width; x++) {
                pixels[offset + x] = matrix.get(x, y) ? 0xFF0F172A : 0xFFFFFFFF;
            }
        }
        return pixels;
    }

    private static byte[] toLuminancePlane(BitMatrix matrix) {
        int width = matrix.getWidth();
        int height = matrix.getHeight();
        byte[] yPlane = new byte[width * height];
        for (int y = 0; y < height; y++) {
            int offset = y * width;
            for (int x = 0; x < width; x++) {
                yPlane[offset + x] = matrix.get(x, y) ? (byte) 0x10 : (byte) 0xEB;
            }
        }
        return yPlane;
    }
}
