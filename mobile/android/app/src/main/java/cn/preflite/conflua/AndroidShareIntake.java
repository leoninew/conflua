package cn.preflite.conflua;

import android.content.ClipData;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.provider.OpenableColumns;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.Base64;
import java.util.Collections;
import java.util.List;

final class AndroidShareIntake {

    static final int MAX_TEXT_LENGTH = 16_000;
    static final int MAX_IMAGE_COUNT = 6;
    static final int MAX_SINGLE_IMAGE_BYTES = 10 * 1024 * 1024;
    static final int MAX_TOTAL_IMAGE_BYTES = 20 * 1024 * 1024;
    static final String INCOMING_SHARE_DIR = "incoming_share";
    static final long STALE_CACHE_AGE_MS = 60L * 60L * 1000L;
    private static final String EXTRA_SHARE_CONSUMED = "cn.preflite.conflua.EXTRA_SHARE_CONSUMED";

    interface StreamSource {
        String mimeType();

        String fileName();

        InputStream openStream() throws IOException;
    }

    static final class CachedImage {
        final String name;
        final String mimeType;
        final File cacheFile;

        CachedImage(String name, String mimeType, File cacheFile) {
            this.name = name;
            this.mimeType = mimeType;
            this.cacheFile = cacheFile;
        }
    }

    static final class PendingShare {
        final String id;
        final String text;
        final List<CachedImage> images;

        PendingShare(String id, String text, List<CachedImage> images) {
            this.id = id;
            this.text = text;
            this.images = images;
        }
    }

    private static final AndroidShareIntake SHARED = new AndroidShareIntake();

    private long nextShareSeq = 1L;
    private PendingShare pendingShare;

    AndroidShareIntake() {}

    static AndroidShareIntake shared() {
        return SHARED;
    }

    synchronized boolean hasPendingShare() {
        return pendingShare != null;
    }

    synchronized boolean ingestIntent(Context context, Intent intent) {
        if (context == null || intent == null) {
            return false;
        }
        if (intent.getBooleanExtra(EXTRA_SHARE_CONSUMED, false)) {
            return false;
        }
        String action = intent.getAction();
        if (!Intent.ACTION_SEND.equals(action) && !Intent.ACTION_SEND_MULTIPLE.equals(action)) {
            return false;
        }
        intent.putExtra(EXTRA_SHARE_CONSUMED, true);

        String rawText = intent.getStringExtra(Intent.EXTRA_TEXT);
        if ((rawText == null || rawText.isEmpty()) && intent.getClipData() != null) {
            ClipData clip = intent.getClipData();
            for (int i = 0; i < clip.getItemCount(); i++) {
                CharSequence seq = clip.getItemAt(i).getText();
                if (seq != null && seq.length() > 0) {
                    rawText = seq.toString();
                    break;
                }
            }
        }

        List<Uri> uris = extractUrisFromIntent(intent, action);
        ContentResolver resolver = context.getContentResolver();
        List<StreamSource> sources = new ArrayList<>(uris.size());
        if (resolver != null) {
            for (Uri uri : uris) {
                if (uri == null) {
                    continue;
                }
                String resolvedMime = resolver.getType(uri);
                String resolvedName = queryDisplayName(resolver, uri);
                sources.add(new StreamSource() {
                    @Override
                    public String mimeType() {
                        return resolvedMime;
                    }

                    @Override
                    public String fileName() {
                        return resolvedName;
                    }

                    @Override
                    public InputStream openStream() throws IOException {
                        try {
                            InputStream stream = resolver.openInputStream(uri);
                            if (stream == null) {
                                throw new IOException("Null stream");
                            }
                            return stream;
                        } catch (SecurityException error) {
                            throw new IOException("Permission denied", error);
                        }
                    }
                });
            }
        }
        File incomingDir = new File(context.getCacheDir(), INCOMING_SHARE_DIR);
        return ingestSources(rawText, sources, incomingDir, System.currentTimeMillis());
    }

    synchronized boolean ingestSources(
        String rawText,
        List<StreamSource> sources,
        File incomingDir,
        long nowMs
    ) {
        AndroidMediaHelper.cleanupStaleFiles(incomingDir, STALE_CACHE_AGE_MS, nowMs);
        String sanitizedText = sanitizeSharedText(rawText);
        List<CachedImage> cachedImages = new ArrayList<>();

        if (sources != null && !sources.isEmpty() && incomingDir != null) {
            if (!incomingDir.exists() && !incomingDir.mkdirs()) {
                cachedImages = Collections.emptyList();
            } else {
                int totalBytes = 0;
                int fileIndex = 1;
                for (StreamSource source : sources) {
                    if (source == null || cachedImages.size() >= MAX_IMAGE_COUNT) {
                        break;
                    }
                    int remainingBudget = MAX_TOTAL_IMAGE_BYTES - totalBytes;
                    if (remainingBudget <= 0) {
                        break;
                    }
                    String normalizedMime = AndroidMediaHelper.normalizeAllowedImageMime(source.mimeType());
                    if (normalizedMime == null) {
                        continue;
                    }
                    int limit = Math.min(MAX_SINGLE_IMAGE_BYTES, remainingBudget);
                    byte[] bytes;
                    try (InputStream in = source.openStream()) {
                        bytes = readStreamBounded(in, limit);
                    } catch (IOException error) {
                        continue;
                    }
                    if (bytes == null || bytes.length == 0) {
                        continue;
                    }
                    String fallbackName = "shared-" + fileIndex + AndroidMediaHelper.extensionForMime(normalizedMime);
                    String rawName = source.fileName();
                    String safeName = AndroidMediaHelper.sanitizeFileName(
                        rawName != null && !rawName.trim().isEmpty() ? rawName : fallbackName,
                        normalizedMime
                    );
                    File cacheFile = new File(
                        incomingDir,
                        "share-" + nextShareSeq + "-" + fileIndex + "-" + safeName
                    );
                    try (FileOutputStream out = new FileOutputStream(cacheFile)) {
                        out.write(bytes);
                        out.flush();
                    } catch (IOException error) {
                        deleteQuietly(cacheFile);
                        continue;
                    }
                    cachedImages.add(new CachedImage(safeName, normalizedMime, cacheFile));
                    totalBytes += bytes.length;
                    fileIndex++;
                }
            }
        }

        if (sanitizedText.isEmpty() && cachedImages.isEmpty()) {
            return false;
        }
        clearPendingShareFilesLocked();
        String shareId = "share-" + (nextShareSeq++);
        pendingShare = new PendingShare(shareId, sanitizedText, cachedImages);
        return true;
    }

    synchronized String consumePendingShareJson() {
        PendingShare current = pendingShare;
        if (current == null) {
            return "";
        }
        pendingShare = null;

        StringBuilder json = new StringBuilder();
        json.append("{\"id\":").append(SimpleJson.quote(current.id))
            .append(",\"text\":").append(SimpleJson.quote(current.text))
            .append(",\"images\":[");
        boolean first = true;
        for (CachedImage image : current.images) {
            byte[] bytes = readCacheFileQuietly(image.cacheFile);
            deleteQuietly(image.cacheFile);
            if (bytes == null || bytes.length == 0) {
                continue;
            }
            if (!first) {
                json.append(',');
            }
            first = false;
            String base64 = Base64.getEncoder().encodeToString(bytes);
            json.append("{\"name\":").append(SimpleJson.quote(image.name))
                .append(",\"mimeType\":").append(SimpleJson.quote(image.mimeType))
                .append(",\"base64\":").append(SimpleJson.quote(base64))
                .append('}');
        }
        json.append("]}");
        return json.toString();
    }

    private void clearPendingShareFilesLocked() {
        if (pendingShare == null) {
            return;
        }
        for (CachedImage image : pendingShare.images) {
            deleteQuietly(image.cacheFile);
        }
        pendingShare = null;
    }

    static String sanitizeSharedText(String raw) {
        if (raw == null || raw.isEmpty()) {
            return "";
        }
        StringBuilder out = new StringBuilder(Math.min(raw.length(), MAX_TEXT_LENGTH));
        for (int i = 0; i < raw.length(); i++) {
            char ch = raw.charAt(i);
            if (ch == '\u0000') {
                continue;
            }
            out.append(ch);
            if (out.length() >= MAX_TEXT_LENGTH) {
                break;
            }
        }
        String result = out.toString();
        return result.trim().isEmpty() ? "" : result;
    }

    static byte[] readStreamBounded(InputStream in, int maxBytes) throws IOException {
        if (in == null || maxBytes <= 0) {
            return null;
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream(Math.min(maxBytes, 16 * 1024));
        byte[] buffer = new byte[8192];
        int total = 0;
        int read;
        while ((read = in.read(buffer)) != -1) {
            total += read;
            if (total > maxBytes) {
                return null;
            }
            out.write(buffer, 0, read);
        }
        return out.toByteArray();
    }

    @SuppressWarnings("deprecation")
    private static List<Uri> extractUrisFromIntent(Intent intent, String action) {
        List<Uri> uris = new ArrayList<>();
        if (Intent.ACTION_SEND.equals(action)) {
            Uri single = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
                ? intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri.class)
                : intent.getParcelableExtra(Intent.EXTRA_STREAM);
            if (single != null) {
                uris.add(single);
            }
        } else if (Intent.ACTION_SEND_MULTIPLE.equals(action)) {
            List<Uri> multiple = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
                ? intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri.class)
                : intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if (multiple != null) {
                for (Uri uri : multiple) {
                    if (uri != null) {
                        uris.add(uri);
                    }
                }
            }
        }
        if (uris.isEmpty() && intent.getClipData() != null) {
            ClipData clip = intent.getClipData();
            for (int i = 0; i < clip.getItemCount(); i++) {
                Uri uri = clip.getItemAt(i).getUri();
                if (uri != null) {
                    uris.add(uri);
                }
            }
        }
        return uris;
    }

    private static String queryDisplayName(ContentResolver resolver, Uri uri) {
        if (resolver == null || uri == null) {
            return null;
        }
        try (Cursor cursor = resolver.query(
            uri,
            new String[] { OpenableColumns.DISPLAY_NAME },
            null,
            null,
            null
        )) {
            if (cursor != null && cursor.moveToFirst()) {
                int index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (index >= 0) {
                    return cursor.getString(index);
                }
            }
        } catch (RuntimeException ignored) {
            // OEM providers may throw on metadata query.
        }
        return uri.getLastPathSegment();
    }

    private static byte[] readCacheFileQuietly(File file) {
        if (file == null || !file.isFile()) {
            return null;
        }
        try (FileInputStream in = new FileInputStream(file)) {
            return readStreamBounded(in, MAX_SINGLE_IMAGE_BYTES);
        } catch (IOException error) {
            return null;
        }
    }

    private static void deleteQuietly(File file) {
        if (file != null && file.exists()) {
            //noinspection ResultOfMethodCallIgnored
            file.delete();
        }
    }
}
