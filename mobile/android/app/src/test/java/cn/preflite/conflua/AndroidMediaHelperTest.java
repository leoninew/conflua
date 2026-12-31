package cn.preflite.conflua;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.util.Base64;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

public final class AndroidMediaHelperTest {

    @Rule
    public final TemporaryFolder tempFolder = new TemporaryFolder();

    @Test
    public void validatesAllowedImageMimeTypesAndExtensions() {
        assertEquals("image/png", AndroidMediaHelper.normalizeAllowedImageMime("image/png"));
        assertEquals("image/png", AndroidMediaHelper.normalizeAllowedImageMime(" IMAGE/PNG; charset=utf-8 "));
        assertEquals("image/jpeg", AndroidMediaHelper.normalizeAllowedImageMime("image/jpeg"));
        assertEquals("image/webp", AndroidMediaHelper.normalizeAllowedImageMime("image/webp"));
        assertEquals("image/gif", AndroidMediaHelper.normalizeAllowedImageMime("image/gif"));

        assertNull(AndroidMediaHelper.normalizeAllowedImageMime(null));
        assertNull(AndroidMediaHelper.normalizeAllowedImageMime(""));
        assertNull(AndroidMediaHelper.normalizeAllowedImageMime("image/svg+xml"));
        assertNull(AndroidMediaHelper.normalizeAllowedImageMime("text/html"));
        assertNull(AndroidMediaHelper.normalizeAllowedImageMime("application/pdf"));

        assertEquals(".png", AndroidMediaHelper.extensionForMime("image/png"));
        assertEquals(".jpg", AndroidMediaHelper.extensionForMime("image/jpeg"));
        assertEquals(".webp", AndroidMediaHelper.extensionForMime("image/webp"));
        assertEquals(".gif", AndroidMediaHelper.extensionForMime("image/gif"));
    }

    @Test
    public void sanitizesFilenamesAgainstTraversalAndInvalidCharacters() {
        assertEquals(
            "photo.png",
            AndroidMediaHelper.sanitizeFileName("../../evil/photo.PNG", "image/png")
        );
        assertEquals(
            "bad_name.jpg",
            AndroidMediaHelper.sanitizeFileName("..\\bad name?.jpeg", "image/jpeg")
        );
        assertEquals(
            "conflua-image.webp",
            AndroidMediaHelper.sanitizeFileName("...", "image/webp")
        );
        String longName = AndroidMediaHelper.sanitizeFileName("a".repeat(120) + ".gif", "image/gif");
        assertTrue(longName.endsWith(".gif"));
        assertTrue(longName.length() <= 84);
    }

    @Test
    public void decodesValidBase64AndRejectsInvalidOrOversizedPayloads() {
        byte[] sample = new byte[] { (byte) 0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A };
        String validB64 = Base64.getEncoder().encodeToString(sample);

        AndroidMediaHelper.DecodedMedia ok = AndroidMediaHelper.decodeMedia(
            "  " + validB64 + "\n",
            "image/png",
            "capture"
        );
        assertTrue(ok.isOk());
        assertEquals("image/png", ok.mimeType);
        assertEquals("capture.png", ok.fileName);
        assertEquals(sample.length, ok.bytes.length);

        AndroidMediaHelper.DecodedMedia badMime = AndroidMediaHelper.decodeMedia(
            validB64, "image/svg+xml", "xss.svg"
        );
        assertFalse(badMime.isOk());
        assertEquals("invalid_media", badMime.errorCode);

        AndroidMediaHelper.DecodedMedia badB64 = AndroidMediaHelper.decodeMedia(
            "not*valid*base64!", "image/png", "img.png"
        );
        assertFalse(badB64.isOk());
        assertEquals("invalid_media", badB64.errorCode);

        String oversizedB64 = "A".repeat(((AndroidMediaHelper.MAX_MEDIA_BYTES + 1024) * 4) / 3);
        AndroidMediaHelper.DecodedMedia tooLarge = AndroidMediaHelper.decodeMedia(
            oversizedB64, "image/png", "huge.png"
        );
        assertFalse(tooLarge.isOk());
        assertEquals("too_large", tooLarge.errorCode);

        assertEquals(
            "{\"ok\":false,\"error\":\"save_failed\"}",
            AndroidMediaHelper.saveImageToGallery(null, validB64, "image/png", "a.png")
        );
        assertEquals(
            "{\"ok\":false,\"error\":\"share_failed\"}",
            AndroidMediaHelper.shareImage(null, validB64, "image/png", "a.png")
        );
    }

    @Test
    public void cleansUpOnlyStaleCachedMediaFiles() throws Exception {
        File dir = tempFolder.newFolder("shared_media");
        File stale = new File(dir, "old.png");
        File fresh = new File(dir, "new.png");
        try (FileOutputStream out = new FileOutputStream(stale)) {
            out.write(1);
        }
        try (FileOutputStream out = new FileOutputStream(fresh)) {
            out.write(2);
        }
        long now = 10_000_000L;
        assertTrue(stale.setLastModified(now - AndroidMediaHelper.STALE_CACHE_AGE_MS - 1000L));
        assertTrue(fresh.setLastModified(now - 60_000L));

        AndroidMediaHelper.cleanupStaleFiles(dir, AndroidMediaHelper.STALE_CACHE_AGE_MS, now);
        assertFalse(stale.exists());
        assertTrue(fresh.exists());
    }

    @Test
    public void streamsLargeMultiChunkBase64WithWhitespaceDirectlyToOutputStream() throws Exception {
        byte[] payload = new byte[48 * 1024 + 17];
        for (int i = 0; i < payload.length; i++) {
            payload[i] = (byte) ((i * 31 + 7) & 0xFF);
        }
        String rawB64 = Base64.getEncoder().encodeToString(payload);
        StringBuilder formatted = new StringBuilder(rawB64.length() + 1024);
        for (int i = 0; i < rawB64.length(); i += 76) {
            formatted.append(rawB64, i, Math.min(rawB64.length(), i + 76)).append("\r\n");
        }

        ByteArrayOutputStream out = new ByteArrayOutputStream();
        AndroidMediaHelper.StreamDecodeResult streamed = AndroidMediaHelper.decodeMediaToStream(
            formatted.toString(), "image/png", "large_shot.png", out
        );
        assertTrue(streamed.isOk());
        assertEquals(payload.length, streamed.bytesWritten);
        assertEquals("image/png", streamed.mimeType);
        assertEquals("large_shot.png", streamed.fileName);
        assertArrayEquals(payload, out.toByteArray());

        // Mid-stream non-ASCII / illegal characters fail cleanly without throwing.
        ByteArrayOutputStream badOut = new ByteArrayOutputStream();
        AndroidMediaHelper.StreamDecodeResult badNonAscii = AndroidMediaHelper.decodeMediaToStream(
            "AAAA\u4E2DAAA", "image/png", "bad.png", badOut
        );
        assertFalse(badNonAscii.isOk());
        assertEquals("invalid_media", badNonAscii.errorCode);
    }
}
