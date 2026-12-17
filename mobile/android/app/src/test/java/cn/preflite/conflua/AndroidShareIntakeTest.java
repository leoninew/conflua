package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

public final class AndroidShareIntakeTest {

    @Rule
    public final TemporaryFolder tempFolder = new TemporaryFolder();

    private static AndroidShareIntake.StreamSource source(
        String mimeType,
        String fileName,
        byte[] bytes
    ) {
        return new AndroidShareIntake.StreamSource() {
            @Override
            public String mimeType() {
                return mimeType;
            }

            @Override
            public String fileName() {
                return fileName;
            }

            @Override
            public InputStream openStream() {
                return new ByteArrayInputStream(bytes);
            }
        };
    }

    @Test
    public void sanitizesSharedTextAndRejectsEmptyShares() throws Exception {
        assertEquals("", AndroidShareIntake.sanitizeSharedText(null));
        assertEquals("", AndroidShareIntake.sanitizeSharedText("  \u0000 \n "));
        assertEquals("Hello\nWorld", AndroidShareIntake.sanitizeSharedText("Hello\u0000\nWorld"));
        String capped = AndroidShareIntake.sanitizeSharedText("Z".repeat(20_000));
        assertEquals(AndroidShareIntake.MAX_TEXT_LENGTH, capped.length());

        AndroidShareIntake intake = new AndroidShareIntake();
        File dir = tempFolder.newFolder("incoming_empty");
        assertFalse(intake.ingestSources("   ", Collections.emptyList(), dir, 1000L));
        assertEquals("", intake.consumePendingShareJson());
    }

    @Test
    public void copiesSharedImagesSafelyAndCleansFilesOnOneShotConsume() throws Exception {
        AndroidShareIntake intake = new AndroidShareIntake();
        File dir = tempFolder.newFolder("incoming_ok");

        File staleFile = new File(dir, "stale.png");
        try (FileOutputStream out = new FileOutputStream(staleFile)) {
            out.write(1);
        }
        long now = 50_000_000L;
        assertTrue(staleFile.setLastModified(now - AndroidShareIntake.STALE_CACHE_AGE_MS - 5000L));

        byte[] pngBytes = new byte[] { 1, 2, 3, 4 };
        byte[] jpegBytes = new byte[] { 5, 6, 7, 8, 9 };
        boolean accepted = intake.ingestSources(
            "Check this\u0000 out",
            Arrays.asList(
                source("application/pdf", "secret.pdf", new byte[] { 1, 2 }),
                source("image/png", "../../evil/pic.png", pngBytes),
                source("image/jpeg", "photo.jpg", jpegBytes)
            ),
            dir,
            now
        );
        assertTrue(accepted);
        assertTrue(intake.hasPendingShare());
        assertFalse(staleFile.exists());
        File[] cachedBefore = dir.listFiles();
        assertNotNull(cachedBefore);
        assertEquals(2, cachedBefore.length);

        String json = intake.consumePendingShareJson();
        assertFalse(intake.hasPendingShare());
        assertEquals("", intake.consumePendingShareJson());
        File[] cachedAfter = dir.listFiles();
        assertNotNull(cachedAfter);
        assertEquals(0, cachedAfter.length);

        Map<String, Object> parsed = SimpleJson.parseObject(json);
        assertNotNull(parsed);
        assertEquals("share-1", parsed.get("id"));
        assertEquals("Check this out", parsed.get("text"));
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> images = (List<Map<String, Object>>) parsed.get("images");
        assertNotNull(images);
        assertEquals(2, images.size());
        assertEquals("pic.png", images.get(0).get("name"));
        assertEquals("image/png", images.get(0).get("mimeType"));
        assertEquals("photo.jpg", images.get(1).get("name"));
        assertEquals("image/jpeg", images.get(1).get("mimeType"));
    }

    @Test
    public void enforcesSingleImageCountAndTotalByteLimits() throws Exception {
        AndroidShareIntake intake = new AndroidShareIntake();
        File dir = tempFolder.newFolder("incoming_limits");

        // Test max count = 6
        List<AndroidShareIntake.StreamSource> eightSmall = new ArrayList<>();
        for (int i = 0; i < 8; i++) {
            eightSmall.add(source("image/png", "img-" + i + ".png", new byte[] { 1, 2, 3 }));
        }
        assertTrue(intake.ingestSources("", eightSmall, dir, 100_000L));
        Map<String, Object> sixParsed = SimpleJson.parseObject(intake.consumePendingShareJson());
        assertNotNull(sixParsed);
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> sixImages = (List<Map<String, Object>>) sixParsed.get("images");
        assertEquals(6, sixImages.size());

        // Test single image > 10 MiB rejected & total > 20 MiB capped
        byte[] oversizedSingle = new byte[AndroidShareIntake.MAX_SINGLE_IMAGE_BYTES + 1];
        byte[] nineMeg = new byte[9 * 1024 * 1024];
        byte[] fiveMeg = new byte[5 * 1024 * 1024];
        assertTrue(intake.ingestSources(
            "",
            Arrays.asList(
                source("image/png", "too-big.png", oversizedSingle),
                source("image/png", "first.png", nineMeg),
                source("image/png", "second.png", nineMeg),
                source("image/png", "third-over-total.png", fiveMeg)
            ),
            dir,
            100_000L
        ));
        Map<String, Object> totalParsed = SimpleJson.parseObject(intake.consumePendingShareJson());
        assertNotNull(totalParsed);
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> totalImages = (List<Map<String, Object>>) totalParsed.get("images");
        assertEquals(2, totalImages.size());
        assertEquals("first.png", totalImages.get(0).get("name"));
        assertEquals("second.png", totalImages.get(1).get("name"));
    }
}
