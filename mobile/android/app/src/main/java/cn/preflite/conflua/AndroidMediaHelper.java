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
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.util.Base64;
import java.util.Locale;

final class AndroidMediaHelper {

    static final int MAX_MEDIA_BYTES = 20 * 1024 * 1024;
    static final String SHARED_MEDIA_DIR = "shared_media";
    static final long STALE_CACHE_AGE_MS = 60L * 60L * 1000L;
    private static final int MAX_BASE_NAME_LENGTH = 80;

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

    static DecodedMedia decodeMedia(String base64Data, String rawMime, String rawFileName) {
        String normalizedMime = normalizeAllowedImageMime(rawMime);
        if (normalizedMime == null || base64Data == null) {
            return DecodedMedia.error("invalid_media");
        }
        String compact = stripWhitespace(base64Data);
        if (compact.isEmpty()) {
            return DecodedMedia.error("invalid_media");
        }
        long estimatedMaxBytes = ((long) compact.length() * 3L) / 4L;
        if (estimatedMaxBytes > MAX_MEDIA_BYTES + 4L) {
            return DecodedMedia.error("too_large");
        }
        byte[] bytes;
        try {
            bytes = Base64.getDecoder().decode(compact);
        } catch (IllegalArgumentException error) {
            return DecodedMedia.error("invalid_media");
        }
        if (bytes.length == 0) {
            return DecodedMedia.error("invalid_media");
        }
        if (bytes.length > MAX_MEDIA_BYTES) {
            return DecodedMedia.error("too_large");
        }
        String safeName = sanitizeFileName(rawFileName, normalizedMime);
        return DecodedMedia.ok(bytes, normalizedMime, safeName);
    }

    static String saveImageToGallery(
        Context context,
        String base64Data,
        String mimeType,
        String fileName
    ) {
        DecodedMedia media = decodeMedia(base64Data, mimeType, fileName);
        if (!media.isOk()) {
            return errorJson(media.errorCode);
        }
        if (context == null) {
            return errorJson("save_failed");
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            return saveImageViaMediaStoreQ(context, media);
        }
        return saveImageLegacyFallback(context, media);
    }

    static String shareImage(
        Activity activity,
        String base64Data,
        String mimeType,
        String fileName
    ) {
        DecodedMedia media = decodeMedia(base64Data, mimeType, fileName);
        if (!media.isOk()) {
            return errorJson(media.errorCode);
        }
        if (activity == null || activity.isFinishing() || activity.isDestroyed()) {
            return errorJson("share_failed");
        }
        File shareDir = new File(activity.getCacheDir(), SHARED_MEDIA_DIR);
        cleanupStaleFiles(shareDir, STALE_CACHE_AGE_MS, System.currentTimeMillis());
        if (!shareDir.exists() && !shareDir.mkdirs()) {
            return errorJson("share_failed");
        }
        File targetFile = new File(shareDir, System.currentTimeMillis() + "-" + media.fileName);
        try (FileOutputStream out = new FileOutputStream(targetFile)) {
            out.write(media.bytes);
            out.flush();
        } catch (IOException error) {
            deleteQuietly(targetFile);
            return errorJson("share_failed");
        }

        try {
            String authority = activity.getPackageName() + ".fileprovider";
            Uri contentUri = FileProvider.getUriForFile(activity, authority, targetFile);
            Intent shareIntent = new Intent(Intent.ACTION_SEND);
            shareIntent.setType(media.mimeType);
            shareIntent.putExtra(Intent.EXTRA_STREAM, contentUri);
            shareIntent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            shareIntent.setClipData(
                ClipData.newUri(activity.getContentResolver(), media.fileName, contentUri)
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

    private static String saveImageViaMediaStoreQ(Context context, DecodedMedia media) {
        ContentResolver resolver = context.getContentResolver();
        if (resolver == null) {
            return errorJson("save_failed");
        }
        ContentValues values = new ContentValues();
        values.put(MediaStore.Images.Media.DISPLAY_NAME, media.fileName);
        values.put(MediaStore.Images.Media.MIME_TYPE, media.mimeType);
        values.put(MediaStore.Images.Media.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/Conflua");
        values.put(MediaStore.Images.Media.IS_PENDING, 1);

        Uri itemUri = null;
        try {
            itemUri = resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values);
            if (itemUri == null) {
                return errorJson("save_failed");
            }
            try (OutputStream out = resolver.openOutputStream(itemUri)) {
                if (out == null) {
                    resolver.delete(itemUri, null, null);
                    return errorJson("save_failed");
                }
                out.write(media.bytes);
                out.flush();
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

    private static String saveImageLegacyFallback(Context context, DecodedMedia media) {
        File baseDir = context.getExternalFilesDir(Environment.DIRECTORY_PICTURES);
        if (baseDir == null) {
            return errorJson("save_failed");
        }
        File targetDir = new File(baseDir, "Conflua");
        if (!targetDir.exists() && !targetDir.mkdirs()) {
            return errorJson("save_failed");
        }
        File outFile = new File(targetDir, System.currentTimeMillis() + "-" + media.fileName);
        try (FileOutputStream out = new FileOutputStream(outFile)) {
            out.write(media.bytes);
            out.flush();
        } catch (IOException | SecurityException error) {
            deleteQuietly(outFile);
            return errorJson("save_failed");
        }
        MediaScannerConnection.scanFile(
            context.getApplicationContext(),
            new String[] { outFile.getAbsolutePath() },
            new String[] { media.mimeType },
            null
        );
        return "{\"ok\":true}";
    }

    private static String stripWhitespace(String raw) {
        StringBuilder out = new StringBuilder(raw.length());
        for (int i = 0; i < raw.length(); i++) {
            char ch = raw.charAt(i);
            if (!Character.isWhitespace(ch)) {
                out.append(ch);
            }
        }
        return out.toString();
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
