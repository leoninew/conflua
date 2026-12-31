package cn.preflite.conflua;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.media.MediaScannerConnection;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.provider.MediaStore;
import androidx.core.content.FileProvider;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Base64;
import java.util.Locale;

final class AndroidMediaHelper {

    static final int MAX_MEDIA_BYTES = 20 * 1024 * 1024;
    static final String SHARED_MEDIA_DIR = "shared_media";
    static final long STALE_CACHE_AGE_MS = 60L * 60L * 1000L;
    private static final int MAX_BASE_NAME_LENGTH = 80;
    private static final int STREAM_BUFFER_BYTES = 16 * 1024;

    static final class MediaMetadata {
        final String mimeType;
        final String fileName;
        final int estimatedBytes;
        final String errorCode;

        private MediaMetadata(String mimeType, String fileName, int estimatedBytes, String errorCode) {
            this.mimeType = mimeType;
            this.fileName = fileName;
            this.estimatedBytes = estimatedBytes;
            this.errorCode = errorCode;
        }

        static MediaMetadata ok(String mimeType, String fileName, int estimatedBytes) {
            return new MediaMetadata(mimeType, fileName, estimatedBytes, "");
        }

        static MediaMetadata error(String errorCode) {
            return new MediaMetadata("", "", 0, errorCode);
        }

        boolean isOk() {
            return errorCode.isEmpty();
        }
    }

    static final class StreamDecodeResult {
        final long bytesWritten;
        final String mimeType;
        final String fileName;
        final String errorCode;

        private StreamDecodeResult(long bytesWritten, String mimeType, String fileName, String errorCode) {
            this.bytesWritten = bytesWritten;
            this.mimeType = mimeType;
            this.fileName = fileName;
            this.errorCode = errorCode;
        }

        static StreamDecodeResult ok(long bytesWritten, String mimeType, String fileName) {
            return new StreamDecodeResult(bytesWritten, mimeType, fileName, "");
        }

        static StreamDecodeResult error(String errorCode) {
            return new StreamDecodeResult(0L, "", "", errorCode);
        }

        boolean isOk() {
            return bytesWritten > 0L && errorCode.isEmpty();
        }
    }

    private static final class WhitespaceSkippingAsciiInputStream extends InputStream {
        private final CharSequence source;
        private final int length;
        private int cursor;

        WhitespaceSkippingAsciiInputStream(CharSequence source) {
            this.source = source;
            this.length = source.length();
        }

        @Override
        public int read() throws IOException {
            while (cursor < length) {
                char ch = source.charAt(cursor++);
                if (Character.isWhitespace(ch)) {
                    continue;
                }
                if (ch > 0x7F) {
                    throw new IllegalArgumentException("Non-ASCII base64 character");
                }
                return ch;
            }
            return -1;
        }

        @Override
        public int read(byte[] buffer, int offset, int count) throws IOException {
            if (buffer == null) {
                throw new NullPointerException("buffer is null");
            }
            if (offset < 0 || count < 0 || count > buffer.length - offset) {
                throw new IndexOutOfBoundsException();
            }
            if (count == 0) {
                return 0;
            }
            int written = 0;
            while (written < count && cursor < length) {
                char ch = source.charAt(cursor++);
                if (Character.isWhitespace(ch)) {
                    continue;
                }
                if (ch > 0x7F) {
                    throw new IllegalArgumentException("Non-ASCII base64 character");
                }
                buffer[offset + written++] = (byte) ch;
            }
            return written == 0 ? -1 : written;
        }
    }

    static final class DecodedMedia {
        final byte[] bytes;
        final String mimeType;
        final String fileName;
        final String errorCode;

        private DecodedMedia(byte[] bytes, String mimeType, String fileName, String errorCode) {
            this.bytes = bytes;
            this.mimeType = mimeType;
            this.fileName = fileName;
            this.errorCode = errorCode;
        }

        static DecodedMedia ok(byte[] bytes, String mimeType, String fileName) {
            return new DecodedMedia(bytes, mimeType, fileName, "");
        }

        static DecodedMedia error(String errorCode) {
            return new DecodedMedia(null, "", "", errorCode);
        }

        boolean isOk() {
            return bytes != null && errorCode.isEmpty();
        }
    }

    private AndroidMediaHelper() {}

    static String normalizeAllowedImageMime(String rawMime) {
        if (rawMime == null) {
            return null;
        }
        String clean = rawMime.trim().toLowerCase(Locale.ROOT);
        int semi = clean.indexOf(';');
        if (semi >= 0) {
            clean = clean.substring(0, semi).trim();
        }
        return switch (clean) {
            case "image/png", "image/jpeg", "image/webp", "image/gif" -> clean;
            default -> null;
        };
    }

    static String extensionForMime(String normalizedMime) {
        if (normalizedMime == null) {
            return "";
        }
        return switch (normalizedMime) {
            case "image/png" -> ".png";
            case "image/jpeg" -> ".jpg";
            case "image/webp" -> ".webp";
            case "image/gif" -> ".gif";
            default -> "";
        };
    }

    static String sanitizeFileName(String rawName, String normalizedMime) {
        String ext = extensionForMime(normalizedMime);
        if (ext.isEmpty()) {
            ext = ".png";
        }
        String candidate = rawName == null ? "" : rawName.trim().replace('\\', '/');
        int slash = candidate.lastIndexOf('/');
        if (slash >= 0) {
            candidate = candidate.substring(slash + 1);
        }
        StringBuilder cleaned = new StringBuilder(candidate.length());
        for (int i = 0; i < candidate.length(); i++) {
            char ch = candidate.charAt(i);
            if (ch < 0x20 || ch == 0x7F) {
                continue;
            }
            if ((ch >= 'A' && ch <= 'Z')
                || (ch >= 'a' && ch <= 'z')
                || (ch >= '0' && ch <= '9')
                || ch == '.'
                || ch == '_'
                || ch == '-') {
                cleaned.append(ch);
            } else {
                cleaned.append('_');
            }
        }
        String base = cleaned.toString().replace("..", "_");
        while (base.startsWith(".") || base.startsWith("_")) {
            base = base.substring(1);
        }
        String lower = base.toLowerCase(Locale.ROOT);
        if (lower.endsWith(".png")
            || lower.endsWith(".jpg")
            || lower.endsWith(".jpeg")
            || lower.endsWith(".webp")
            || lower.endsWith(".gif")) {
            int dot = base.lastIndexOf('.');
            if (dot > 0) {
                base = base.substring(0, dot);
            }
        }
        while (base.endsWith(".") || base.endsWith("_")) {
            base = base.substring(0, base.length() - 1);
        }
        if (base.length() > MAX_BASE_NAME_LENGTH) {
            base = base.substring(0, MAX_BASE_NAME_LENGTH);
        }
        if (base.isEmpty()) {
            base = "conflua-image";
        }
        return base + ext;
    }

    private static boolean isBase64DataChar(char ch) {
        return (ch >= 'A' && ch <= 'Z')
            || (ch >= 'a' && ch <= 'z')
            || (ch >= '0' && ch <= '9')
            || ch == '+'
            || ch == '/';
    }

    static MediaMetadata validateMediaMetadata(
        String base64Data,
        String rawMime,
        String rawFileName
    ) {
        String normalizedMime = normalizeAllowedImageMime(rawMime);
        if (normalizedMime == null || base64Data == null) {
            return MediaMetadata.error("invalid_media");
        }
        long nonWsCount = 0L;
        int paddingCount = 0;
        int len = base64Data.length();
        for (int i = 0; i < len; i++) {
            char ch = base64Data.charAt(i);
            if (Character.isWhitespace(ch)) {
                continue;
            }
            if (ch == '=') {
                paddingCount++;
                if (paddingCount > 2) {
                    return MediaMetadata.error("invalid_media");
                }
            } else if (paddingCount > 0 || !isBase64DataChar(ch)) {
                return MediaMetadata.error("invalid_media");
            }
            nonWsCount++;
        }
        if (nonWsCount == 0L || (nonWsCount & 3L) == 1L) {
            return MediaMetadata.error("invalid_media");
        }
        long estimatedBytes = ((nonWsCount * 3L) / 4L) - paddingCount;
        if (estimatedBytes <= 0L) {
            return MediaMetadata.error("invalid_media");
        }
        if (estimatedBytes > MAX_MEDIA_BYTES) {
            return MediaMetadata.error("too_large");
        }
        String safeName = sanitizeFileName(rawFileName, normalizedMime);
        return MediaMetadata.ok(normalizedMime, safeName, (int) estimatedBytes);
    }

    static StreamDecodeResult decodeMediaToStream(
        String base64Data,
        String rawMime,
        String rawFileName,
        OutputStream output
    ) throws IOException {
        MediaMetadata meta = validateMediaMetadata(base64Data, rawMime, rawFileName);
        if (!meta.isOk()) {
            return StreamDecodeResult.error(meta.errorCode);
        }
        return decodeValidatedMediaToStream(base64Data, meta, output);
    }

    private static StreamDecodeResult decodeValidatedMediaToStream(
        String base64Data,
        MediaMetadata meta,
        OutputStream output
    ) throws IOException {
        if (output == null) {
            return StreamDecodeResult.error("invalid_media");
        }
        byte[] buffer = new byte[STREAM_BUFFER_BYTES];
        long totalWritten = 0L;
        try (InputStream decodedStream = Base64.getDecoder().wrap(
            new WhitespaceSkippingAsciiInputStream(base64Data)
        )) {
            while (true) {
                int read;
                try {
                    read = decodedStream.read(buffer, 0, buffer.length);
                } catch (IOException | IllegalArgumentException decodeError) {
                    return StreamDecodeResult.error("invalid_media");
                }
                if (read < 0) {
                    break;
                }
                totalWritten += read;
                if (totalWritten > MAX_MEDIA_BYTES) {
                    return StreamDecodeResult.error("too_large");
                }
                output.write(buffer, 0, read);
            }
        }
        if (totalWritten == 0L) {
            return StreamDecodeResult.error("invalid_media");
        }
        output.flush();
        return StreamDecodeResult.ok(totalWritten, meta.mimeType, meta.fileName);
    }

    static DecodedMedia decodeMedia(String base64Data, String rawMime, String rawFileName) {
        MediaMetadata meta = validateMediaMetadata(base64Data, rawMime, rawFileName);
        if (!meta.isOk()) {
            return DecodedMedia.error(meta.errorCode);
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream(Math.max(64, meta.estimatedBytes));
        try {
            StreamDecodeResult result = decodeValidatedMediaToStream(base64Data, meta, out);
            if (!result.isOk()) {
                return DecodedMedia.error(result.errorCode);
            }
            return DecodedMedia.ok(out.toByteArray(), result.mimeType, result.fileName);
        } catch (IOException error) {
            return DecodedMedia.error("invalid_media");
        }
    }

    static String saveImageToGallery(
        Context context,
        String base64Data,
        String mimeType,
        String fileName
    ) {
        MediaMetadata meta = validateMediaMetadata(base64Data, mimeType, fileName);
        if (!meta.isOk()) {
            return errorJson(meta.errorCode);
        }
        if (context == null) {
            return errorJson("save_failed");
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            return saveImageViaMediaStoreQ(context, base64Data, meta);
        }
        return saveImageLegacyFallback(context, base64Data, meta);
    }

    static String shareImage(
        Activity activity,
        String base64Data,
        String mimeType,
        String fileName
    ) {
        MediaMetadata meta = validateMediaMetadata(base64Data, mimeType, fileName);
        if (!meta.isOk()) {
            return errorJson(meta.errorCode);
        }
        if (activity == null || activity.isFinishing() || activity.isDestroyed()) {
            return errorJson("share_failed");
        }
        File shareDir = new File(activity.getCacheDir(), SHARED_MEDIA_DIR);
        cleanupStaleFiles(shareDir, STALE_CACHE_AGE_MS, System.currentTimeMillis());
        if (!shareDir.exists() && !shareDir.mkdirs()) {
            return errorJson("share_failed");
        }
        File targetFile = new File(shareDir, System.currentTimeMillis() + "-" + meta.fileName);
        StreamDecodeResult decoded;
        try (FileOutputStream out = new FileOutputStream(targetFile)) {
            decoded = decodeValidatedMediaToStream(base64Data, meta, out);
        } catch (IOException error) {
            deleteQuietly(targetFile);
            return errorJson("share_failed");
        }
        if (!decoded.isOk()) {
            deleteQuietly(targetFile);
            return errorJson(decoded.errorCode);
        }

        try {
            String authority = activity.getPackageName() + ".fileprovider";
            Uri contentUri = FileProvider.getUriForFile(activity, authority, targetFile);
            Intent shareIntent = new Intent(Intent.ACTION_SEND);
            shareIntent.setType(meta.mimeType);
            shareIntent.putExtra(Intent.EXTRA_STREAM, contentUri);
            shareIntent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            shareIntent.setClipData(
                ClipData.newUri(activity.getContentResolver(), meta.fileName, contentUri)
            );
            Intent chooser = Intent.createChooser(
                shareIntent,
                activity.getString(R.string.share_image_chooser_title)
            );
            activity.startActivity(chooser);
            return "{\"ok\":true}";
        } catch (ActivityNotFoundException | IllegalArgumentException | SecurityException error) {
            deleteQuietly(targetFile);
            return errorJson("share_failed");
        }
    }

    static void cleanupStaleFiles(File dir, long maxAgeMs, long nowMs) {
        if (dir == null || !dir.isDirectory()) {
            return;
        }
        File[] children = dir.listFiles();
        if (children == null) {
            return;
        }
        long cutoff = nowMs - maxAgeMs;
        for (File child : children) {
            if (child != null && child.isFile() && child.lastModified() < cutoff) {
                deleteQuietly(child);
            }
        }
    }

    private static String saveImageViaMediaStoreQ(
        Context context,
        String base64Data,
        MediaMetadata meta
    ) {
        ContentResolver resolver = context.getContentResolver();
        if (resolver == null) {
            return errorJson("save_failed");
        }
        ContentValues values = new ContentValues();
        values.put(MediaStore.Images.Media.DISPLAY_NAME, meta.fileName);
        values.put(MediaStore.Images.Media.MIME_TYPE, meta.mimeType);
        values.put(MediaStore.Images.Media.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/Conflua");
        values.put(MediaStore.Images.Media.IS_PENDING, 1);

        Uri itemUri = null;
        try {
            itemUri = resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values);
            if (itemUri == null) {
                return errorJson("save_failed");
            }
            StreamDecodeResult decoded;
            try (OutputStream out = resolver.openOutputStream(itemUri)) {
                if (out == null) {
                    resolver.delete(itemUri, null, null);
                    return errorJson("save_failed");
                }
                decoded = decodeValidatedMediaToStream(base64Data, meta, out);
            }
            if (!decoded.isOk()) {
                resolver.delete(itemUri, null, null);
                return errorJson(decoded.errorCode);
            }
            ContentValues doneValues = new ContentValues();
            doneValues.put(MediaStore.Images.Media.IS_PENDING, 0);
            resolver.update(itemUri, doneValues, null, null);
            return "{\"ok\":true}";
        } catch (IOException | RuntimeException error) {
            if (itemUri != null) {
                try {
                    resolver.delete(itemUri, null, null);
                } catch (RuntimeException ignored) {
                    // Best-effort cleanup of incomplete MediaStore row.
                }
            }
            return errorJson("save_failed");
        }
    }

    private static String saveImageLegacyFallback(
        Context context,
        String base64Data,
        MediaMetadata meta
    ) {
        File baseDir = context.getExternalFilesDir(Environment.DIRECTORY_PICTURES);
        if (baseDir == null) {
            return errorJson("save_failed");
        }
        File targetDir = new File(baseDir, "Conflua");
        if (!targetDir.exists() && !targetDir.mkdirs()) {
            return errorJson("save_failed");
        }
        File outFile = new File(targetDir, System.currentTimeMillis() + "-" + meta.fileName);
        StreamDecodeResult decoded;
        try (FileOutputStream out = new FileOutputStream(outFile)) {
            decoded = decodeValidatedMediaToStream(base64Data, meta, out);
        } catch (IOException | SecurityException error) {
            deleteQuietly(outFile);
            return errorJson("save_failed");
        }
        if (!decoded.isOk()) {
            deleteQuietly(outFile);
            return errorJson(decoded.errorCode);
        }
        MediaScannerConnection.scanFile(
            context.getApplicationContext(),
            new String[] { outFile.getAbsolutePath() },
            new String[] { meta.mimeType },
            null
        );
        return "{\"ok\":true}";
    }

    private static void deleteQuietly(File file) {
        if (file != null && file.exists()) {
            //noinspection ResultOfMethodCallIgnored
            file.delete();
        }
    }

    private static String errorJson(String code) {
        return "{\"ok\":false,\"error\":" + SimpleJson.quote(code) + "}";
    }
}
