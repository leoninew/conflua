package cn.preflite.conflua;

import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.SystemClock;
import android.provider.Settings;
import androidx.core.content.FileProvider;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.SocketTimeoutException;
import java.net.URI;
import java.net.URL;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Manages GitHub Release update discovery, manual APK download, SHA-256 + package verification,
 * unknown-sources permission handoff, and FileProvider package installation on Android.
 */
final class AppUpdateManager {

    static final String STATUS_IDLE = "idle";
    static final String STATUS_CHECKING = "checking";
    static final String STATUS_UP_TO_DATE = "up_to_date";
    static final String STATUS_AVAILABLE = "available";
    static final String STATUS_DOWNLOADING = "downloading";
    static final String STATUS_VERIFYING = "verifying";
    static final String STATUS_PERMISSION_REQUIRED = "permission_required";
    static final String STATUS_READY_TO_INSTALL = "ready_to_install";
    static final String STATUS_INSTALLING = "installing";
    static final String STATUS_ERROR = "error";

    private static final long CHECK_COOLDOWN_MS = 6L * 3600L * 1000L;
    private static final long PROGRESS_EMIT_INTERVAL_MS = 250L;
    private static final int DOWNLOAD_CONNECT_TIMEOUT_MS = 15_000;
    private static final int DOWNLOAD_READ_TIMEOUT_MS = 30_000;

    interface HostCallbacks {
        void onStateChanged(String snapshotJson);
        void onRequestInstallPermission(Intent settingsIntent);
        void onLaunchInstaller(Intent installIntent);
    }

    private final Context appContext;
    private final String currentVersion;
    private final long currentVersionCode;
    private final File updatesDir;
    private final GitHubReleaseUpdateChecker checker;
    private final HostCallbacks callbacks;
    private final ExecutorService executor = Executors.newSingleThreadExecutor(task -> {
        Thread thread = new Thread(task, "conflua-android-update");
        thread.setDaemon(true);
        return thread;
    });

    private final Object lock = new Object();
    private boolean destroyed;
    private long generation;
    private AtomicBoolean cancelFlag = new AtomicBoolean(false);
    private String status = STATUS_IDLE;
    private GitHubReleaseUpdateChecker.ReleaseCandidate candidate;
    private File downloadedApk;
    private long downloadedBytes;
    private long totalBytes = -1L;
    private int progress = -1;
    private String errorCode;
    private String errorMessage;
    private long checkedAt = -1L;

    AppUpdateManager(
        Context context,
        String currentVersion,
        long currentVersionCode,
        HostCallbacks callbacks
    ) {
        this.appContext = context.getApplicationContext();
        this.currentVersion = currentVersion != null && !currentVersion.trim().isEmpty()
            ? currentVersion.trim()
            : "0.0.0";
        this.currentVersionCode = Math.max(0L, currentVersionCode);
        this.updatesDir = new File(appContext.getCacheDir(), "updates");
        this.checker = new GitHubReleaseUpdateChecker();
        this.callbacks = callbacks;
    }

    void cleanupStaleDownloadsAsync() {
        executor.execute(() -> {
            if (!updatesDir.isDirectory()) {
                return;
            }
            File[] files = updatesDir.listFiles();
            if (files == null) {
                return;
            }
            for (File file : files) {
                if (file == null || !file.isFile()) {
                    continue;
                }
                String name = file.getName();
                if (name.endsWith(".part")) {
                    //noinspection ResultOfMethodCallIgnored
                    file.delete();
                    continue;
                }
                if (name.endsWith(".apk")) {
                    PackageInfo info = readArchivePackageInfo(file);
                    if (info == null
                        || !appContext.getPackageName().equals(info.packageName)
                        || packageVersionCode(info) <= currentVersionCode) {
                        //noinspection ResultOfMethodCallIgnored
                        file.delete();
                    }
                }
            }
        });
    }

    String getStateJson() {
        synchronized (lock) {
            return buildSnapshotJsonLocked();
        }
    }

    String checkForUpdate(boolean manual) {
        final long activeGen;
        final String snapshot;
        synchronized (lock) {
            if (destroyed) {
                return buildSnapshotJsonLocked();
            }
            if (STATUS_CHECKING.equals(status)
                || STATUS_DOWNLOADING.equals(status)
                || STATUS_VERIFYING.equals(status)) {
                return buildSnapshotJsonLocked();
            }
            long now = System.currentTimeMillis();
            if (!manual
                && checkedAt > 0
                && (STATUS_UP_TO_DATE.equals(status)
                    || STATUS_AVAILABLE.equals(status)
                    || STATUS_READY_TO_INSTALL.equals(status)
                    || STATUS_PERMISSION_REQUIRED.equals(status))
                && (now - checkedAt) < CHECK_COOLDOWN_MS) {
                return buildSnapshotJsonLocked();
            }
            generation++;
            activeGen = generation;
            status = STATUS_CHECKING;
            errorCode = null;
            errorMessage = null;
            snapshot = buildSnapshotJsonLocked();
        }
        emit(snapshot);
        executor.execute(() -> runCheck(activeGen));
        return snapshot;
    }

    String downloadUpdate() {
        final long activeGen;
        final GitHubReleaseUpdateChecker.ReleaseCandidate target;
        final AtomicBoolean activeCancel;
        final String snapshot;
        synchronized (lock) {
            if (destroyed) {
                return buildSnapshotJsonLocked();
            }
            if (candidate == null) {
                status = STATUS_ERROR;
                errorCode = "no_update_available";
                errorMessage = "No available update to download.";
                String err = buildSnapshotJsonLocked();
                emit(err);
                return err;
            }
            if (STATUS_DOWNLOADING.equals(status) || STATUS_VERIFYING.equals(status)) {
                return buildSnapshotJsonLocked();
            }
            if (downloadedApk != null && downloadedApk.isFile() && isValidDownloadedApk(downloadedApk, candidate)) {
                return prepareAndLaunchInstallLocked();
            }
            generation++;
            activeGen = generation;
            cancelFlag = new AtomicBoolean(false);
            activeCancel = cancelFlag;
            target = candidate;
            status = STATUS_DOWNLOADING;
            downloadedBytes = 0L;
            totalBytes = target.assetSize;
            progress = target.assetSize > 0 ? 0 : -1;
            errorCode = null;
            errorMessage = null;
            snapshot = buildSnapshotJsonLocked();
        }
        emit(snapshot);
        executor.execute(() -> runDownload(activeGen, target, activeCancel));
        return snapshot;
    }

    String cancelDownload() {
        final String snapshot;
        synchronized (lock) {
            if (!STATUS_DOWNLOADING.equals(status) && !STATUS_VERIFYING.equals(status)) {
                return buildSnapshotJsonLocked();
            }
            generation++;
            cancelFlag.set(true);
            status = candidate != null ? STATUS_AVAILABLE : STATUS_IDLE;
            downloadedBytes = 0L;
            totalBytes = candidate != null ? candidate.assetSize : -1L;
            progress = -1;
            errorCode = null;
            errorMessage = null;
            snapshot = buildSnapshotJsonLocked();
        }
        emit(snapshot);
        return snapshot;
    }

    String installUpdate() {
        synchronized (lock) {
            if (destroyed) {
                return buildSnapshotJsonLocked();
            }
            return prepareAndLaunchInstallLocked();
        }
    }

    void onInstallPermissionResult(boolean granted) {
        synchronized (lock) {
            if (destroyed) {
                return;
            }
            if (downloadedApk == null || !downloadedApk.isFile()) {
                return;
            }
            if (granted) {
                prepareAndLaunchInstallLocked();
            } else {
                status = STATUS_PERMISSION_REQUIRED;
                errorCode = null;
                errorMessage = null;
                emit(buildSnapshotJsonLocked());
            }
        }
    }

    void shutdown() {
        synchronized (lock) {
            destroyed = true;
            generation++;
            cancelFlag.set(true);
        }
        executor.shutdownNow();
    }

    private void runCheck(long activeGen) {
        GitHubReleaseUpdateChecker.CheckResult result = checker.fetchLatestRelease(currentVersion);
        long now = System.currentTimeMillis();
        final String snapshot;
        synchronized (lock) {
            if (destroyed || activeGen != generation) {
                return;
            }
            checkedAt = now;
            if (!result.ok) {
                status = STATUS_ERROR;
                errorCode = result.errorCode;
                errorMessage = result.errorMessage;
                snapshot = buildSnapshotJsonLocked();
            } else {
                GitHubReleaseUpdateChecker.ReleaseCandidate found = result.candidate;
                errorCode = null;
                errorMessage = null;
                if (found == null
                    || !GitHubReleaseUpdateChecker.isNewerVersion(
                        found.version,
                        found.versionCode,
                        currentVersion,
                        currentVersionCode
                    )) {
                    candidate = found;
                    downloadedApk = null;
                    downloadedBytes = 0L;
                    totalBytes = -1L;
                    progress = -1;
                    status = STATUS_UP_TO_DATE;
                } else {
                    candidate = found;
                    File cached = new File(updatesDir, found.assetName);
                    if (cached.isFile() && isValidDownloadedApk(cached, found)) {
                        downloadedApk = cached;
                        downloadedBytes = cached.length();
                        totalBytes = cached.length();
                        progress = 100;
                        status = canRequestPackageInstalls()
                            ? STATUS_READY_TO_INSTALL
                            : STATUS_PERMISSION_REQUIRED;
                    } else {
                        downloadedApk = null;
                        downloadedBytes = 0L;
                        totalBytes = found.assetSize;
                        progress = -1;
                        status = STATUS_AVAILABLE;
                    }
                }
                snapshot = buildSnapshotJsonLocked();
            }
        }
        emit(snapshot);
    }

    private void runDownload(
        long activeGen,
        GitHubReleaseUpdateChecker.ReleaseCandidate target,
        AtomicBoolean activeCancel
    ) {
        if (!updatesDir.isDirectory() && !updatesDir.mkdirs()) {
            failDownload(activeGen, activeCancel, "storage_error", "Unable to create update cache directory.");
            return;
        }
        File partFile = new File(updatesDir, target.assetName + ".part");
        File finalFile = new File(updatesDir, target.assetName);
        if (partFile.exists()) {
            //noinspection ResultOfMethodCallIgnored
            partFile.delete();
        }

        try {
            String expectedSha256 = target.expectedSha256;
            if (expectedSha256 == null && target.sha256Url != null) {
                expectedSha256 = checker.fetchOptionalSha256(target.sha256Url, currentVersion);
            }

            HttpURLConnection conn = openDownloadConnection(target.downloadUrl);
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            long written = 0L;
            long expectedTotal = target.assetSize;
            long contentLen = -1L;
            try {
                contentLen = conn.getContentLengthLong();
                if (contentLen > 0) {
                    expectedTotal = contentLen;
                }
                long lastEmitAt = SystemClock.elapsedRealtime();
                try (
                    InputStream input = conn.getInputStream();
                    FileOutputStream output = new FileOutputStream(partFile)
                ) {
                    byte[] buffer = new byte[32 * 1024];
                    int read;
                    while ((read = input.read(buffer)) != -1) {
                        if (activeCancel.get() || destroyed) {
                            //noinspection ResultOfMethodCallIgnored
                            partFile.delete();
                            return;
                        }
                        output.write(buffer, 0, read);
                        digest.update(buffer, 0, read);
                        written += read;
                        long now = SystemClock.elapsedRealtime();
                        if (now - lastEmitAt >= PROGRESS_EMIT_INTERVAL_MS) {
                            lastEmitAt = now;
                            emitProgress(activeGen, written, expectedTotal);
                        }
                    }
                    output.flush();
                }
            } finally {
                conn.disconnect();
            }

            if (activeCancel.get() || destroyed) {
                //noinspection ResultOfMethodCallIgnored
                partFile.delete();
                return;
            }

            emitVerifying(activeGen, written, expectedTotal > 0 ? expectedTotal : written);

            verifyDownloadedByteCount(written, contentLen, target.assetSize);
            if (expectedSha256 != null) {
                String actualSha256 = toHex(digest.digest());
                if (!expectedSha256.equalsIgnoreCase(actualSha256)) {
                    throw new VerificationException("Downloaded APK SHA-256 verification failed.");
                }
            }

            PackageInfo archiveInfo = readArchivePackageInfo(partFile);
            if (archiveInfo == null) {
                throw new VerificationException("Downloaded APK could not be parsed.");
            }
            if (!appContext.getPackageName().equals(archiveInfo.packageName)) {
                throw new VerificationException("Downloaded APK package name mismatch.");
            }
            if (packageVersionCode(archiveInfo) <= currentVersionCode) {
                throw new VerificationException("Downloaded APK version is not newer than installed app.");
            }

            if (finalFile.exists()) {
                //noinspection ResultOfMethodCallIgnored
                finalFile.delete();
            }
            if (!partFile.renameTo(finalFile)) {
                throw new IOException("Failed to finalize downloaded APK.");
            }

            synchronized (lock) {
                if (destroyed || activeGen != generation || activeCancel.get()) {
                    return;
                }
                downloadedApk = finalFile;
                downloadedBytes = written;
                totalBytes = written;
                progress = 100;
                prepareAndLaunchInstallLocked();
            }
        } catch (IncompleteDownloadException interrupted) {
            //noinspection ResultOfMethodCallIgnored
            partFile.delete();
            failDownload(activeGen, activeCancel, "download_interrupted", interrupted.getMessage());
        } catch (VerificationException verifyError) {
            //noinspection ResultOfMethodCallIgnored
            partFile.delete();
            failDownload(activeGen, activeCancel, "verification_failed", verifyError.getMessage());
        } catch (SocketTimeoutException timeout) {
            //noinspection ResultOfMethodCallIgnored
            partFile.delete();
            failDownload(activeGen, activeCancel, "timeout", "Timed out downloading APK.");
        } catch (NoSuchAlgorithmException | IOException ioError) {
            //noinspection ResultOfMethodCallIgnored
            partFile.delete();
            String msg = ioError.getMessage();
            failDownload(
                activeGen,
                activeCancel,
                "download_failed",
                msg != null && !msg.trim().isEmpty() ? msg.trim() : "Failed to download APK."
            );
        }
    }

    private String prepareAndLaunchInstallLocked() {
        if (downloadedApk == null || !downloadedApk.isFile()) {
            status = STATUS_ERROR;
            errorCode = "download_missing";
            errorMessage = "Downloaded APK is missing. Please download again.";
            String snap = buildSnapshotJsonLocked();
            emit(snap);
            return snap;
        }
        if (!canRequestPackageInstalls()) {
            status = STATUS_PERMISSION_REQUIRED;
            errorCode = null;
            errorMessage = null;
            String snap = buildSnapshotJsonLocked();
            emit(snap);
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                Intent settingsIntent = new Intent(
                    Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.parse("package:" + appContext.getPackageName())
                );
                callbacks.onRequestInstallPermission(settingsIntent);
            }
            return snap;
        }
        Uri contentUri = FileProvider.getUriForFile(
            appContext,
            appContext.getPackageName() + ".fileprovider",
            downloadedApk
        );
        Intent installIntent = new Intent(Intent.ACTION_VIEW);
        installIntent.setDataAndType(contentUri, "application/vnd.android.package-archive");
        installIntent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        installIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        status = STATUS_INSTALLING;
        errorCode = null;
        errorMessage = null;
        String snap = buildSnapshotJsonLocked();
        emit(snap);
        callbacks.onLaunchInstaller(installIntent);
        return snap;
    }

    private HttpURLConnection openDownloadConnection(String initialUrl) throws IOException {
        String currentUrl = initialUrl;
        for (int redirects = 0; redirects < 6; redirects++) {
            if (!GitHubReleaseUpdateChecker.isTrustedGitHubUrl(currentUrl)) {
                throw new IOException("Refused untrusted download URL.");
            }
            HttpURLConnection conn = (HttpURLConnection) new URL(currentUrl).openConnection();
            conn.setInstanceFollowRedirects(false);
            conn.setUseCaches(false);
            conn.setConnectTimeout(DOWNLOAD_CONNECT_TIMEOUT_MS);
            conn.setReadTimeout(DOWNLOAD_READ_TIMEOUT_MS);
            conn.setRequestMethod("GET");
            conn.setRequestProperty("User-Agent", "Conflua-Android/" + currentVersion);
            int code = conn.getResponseCode();
            if (code == 301 || code == 302 || code == 303 || code == 307 || code == 308) {
                String location = conn.getHeaderField("Location");
                conn.disconnect();
                if (location == null || location.trim().isEmpty()) {
                    throw new IOException("Download redirect missing Location header.");
                }
                currentUrl = URI.create(currentUrl).resolve(location.trim()).toString();
                continue;
            }
            if (code < 200 || code >= 300) {
                conn.disconnect();
                throw new IOException("Download returned HTTP " + code);
            }
            return conn;
        }
        throw new IOException("Too many download redirects.");
    }

    private boolean isValidDownloadedApk(
        File apkFile,
        GitHubReleaseUpdateChecker.ReleaseCandidate target
    ) {
        if (!apkFile.isFile()) {
            return false;
        }
        if (target.assetSize > 0 && apkFile.length() != target.assetSize) {
            return false;
        }
        if (target.expectedSha256 != null) {
            try {
                String actual = computeFileSha256(apkFile);
                if (!target.expectedSha256.equalsIgnoreCase(actual)) {
                    return false;
                }
            } catch (IOException | NoSuchAlgorithmException error) {
                return false;
            }
        }
        PackageInfo info = readArchivePackageInfo(apkFile);
        return info != null
            && appContext.getPackageName().equals(info.packageName)
            && packageVersionCode(info) > currentVersionCode;
    }

    private PackageInfo readArchivePackageInfo(File apkFile) {
        try {
            PackageManager pm = appContext.getPackageManager();
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                return pm.getPackageArchiveInfo(
                    apkFile.getAbsolutePath(),
                    PackageManager.PackageInfoFlags.of(0)
                );
            }
            @SuppressWarnings("deprecation")
            PackageInfo legacy = pm.getPackageArchiveInfo(apkFile.getAbsolutePath(), 0);
            return legacy;
        } catch (RuntimeException error) {
            return null;
        }
    }

    private boolean canRequestPackageInstalls() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) {
            return true;
        }
        try {
            return appContext.getPackageManager().canRequestPackageInstalls();
        } catch (RuntimeException error) {
            return false;
        }
    }

    private static long packageVersionCode(PackageInfo info) {
        if (info == null) {
            return 0L;
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            return info.getLongVersionCode();
        }
        @SuppressWarnings("deprecation")
        long legacy = info.versionCode;
        return legacy;
    }

    private void emitProgress(long activeGen, long written, long total) {
        final String snapshot;
        synchronized (lock) {
            if (destroyed || activeGen != generation) {
                return;
            }
            downloadedBytes = written;
            totalBytes = total;
            progress = total > 0 ? (int) Math.min(100L, (written * 100L) / total) : -1;
            snapshot = buildSnapshotJsonLocked();
        }
        emit(snapshot);
    }

    private void emitVerifying(long activeGen, long written, long total) {
        final String snapshot;
        synchronized (lock) {
            if (destroyed || activeGen != generation) {
                return;
            }
            status = STATUS_VERIFYING;
            downloadedBytes = written;
            totalBytes = total;
            progress = 100;
            snapshot = buildSnapshotJsonLocked();
        }
        emit(snapshot);
    }

    private void failDownload(long activeGen, AtomicBoolean activeCancel, String code, String message) {
        final String snapshot;
        synchronized (lock) {
            if (destroyed || activeGen != generation || activeCancel.get()) {
                return;
            }
            status = STATUS_ERROR;
            errorCode = code;
            errorMessage = message;
            snapshot = buildSnapshotJsonLocked();
        }
        emit(snapshot);
    }

    private void emit(String snapshotJson) {
        if (callbacks != null && snapshotJson != null) {
            callbacks.onStateChanged(snapshotJson);
        }
    }

    private String buildSnapshotJsonLocked() {
        StringBuilder out = new StringBuilder(384);
        out.append('{');
        out.append("\"platform\":\"android\"");
        out.append(",\"status\":").append(SimpleJson.quote(status));
        out.append(",\"currentVersion\":").append(SimpleJson.quote(currentVersion));
        out.append(",\"latestVersion\":")
            .append(SimpleJson.quote(candidate != null ? candidate.version : null));
        out.append(",\"releaseTag\":")
            .append(SimpleJson.quote(candidate != null ? candidate.releaseTag : null));
        out.append(",\"releaseName\":")
            .append(SimpleJson.quote(candidate != null ? candidate.releaseName : null));
        out.append(",\"releaseUrl\":")
            .append(SimpleJson.quote(candidate != null ? candidate.releaseUrl : null));
        out.append(",\"releaseNotes\":")
            .append(SimpleJson.quote(candidate != null ? candidate.releaseNotes : null));
        out.append(",\"publishedAt\":")
            .append(SimpleJson.quote(candidate != null ? candidate.publishedAt : null));
        out.append(",\"assetName\":")
            .append(SimpleJson.quote(candidate != null ? candidate.assetName : null));
        out.append(",\"assetSize\":")
            .append(candidate != null && candidate.assetSize > 0 ? candidate.assetSize : "null");
        out.append(",\"downloadedBytes\":").append(downloadedBytes);
        out.append(",\"totalBytes\":").append(totalBytes > 0 ? totalBytes : "null");
        out.append(",\"progress\":").append(progress >= 0 ? progress : "null");
        out.append(",\"downloadedPath\":")
            .append(SimpleJson.quote(downloadedApk != null ? downloadedApk.getAbsolutePath() : null));
        out.append(",\"canApplyInPlace\":true");
        out.append(",\"errorCode\":").append(SimpleJson.quote(errorCode));
        out.append(",\"errorMessage\":").append(SimpleJson.quote(errorMessage));
        out.append(",\"checkedAt\":").append(checkedAt > 0 ? checkedAt : "null");
        out.append('}');
        return out.toString();
    }

    private static String computeFileSha256(File file) throws IOException, NoSuchAlgorithmException {
        MessageDigest digest = MessageDigest.getInstance("SHA-256");
        try (InputStream input = new FileInputStream(file)) {
            byte[] buffer = new byte[32 * 1024];
            int read;
            while ((read = input.read(buffer)) != -1) {
                digest.update(buffer, 0, read);
            }
        }
        return toHex(digest.digest());
    }

    private static String toHex(byte[] bytes) {
        StringBuilder sb = new StringBuilder(bytes.length * 2);
        for (byte b : bytes) {
            sb.append(String.format(Locale.ROOT, "%02x", b & 0xff));
        }
        return sb.toString();
    }

    static void verifyDownloadedByteCount(
        long written,
        long contentLength,
        long expectedAssetSize
    ) throws IncompleteDownloadException, VerificationException {
        if (contentLength > 0 && written < contentLength) {
            throw new IncompleteDownloadException(written, contentLength);
        }
        if (contentLength <= 0 && expectedAssetSize > 0 && written < expectedAssetSize) {
            throw new IncompleteDownloadException(written, expectedAssetSize);
        }
        if (expectedAssetSize > 0 && written != expectedAssetSize) {
            throw new VerificationException(
                "Downloaded APK size ("
                    + written
                    + " bytes) does not match release metadata ("
                    + expectedAssetSize
                    + " bytes)."
            );
        }
    }

    static final class IncompleteDownloadException extends IOException {
        final long downloadedBytes;
        final long expectedBytes;

        IncompleteDownloadException(long downloadedBytes, long expectedBytes) {
            super(
                "Download stream ended early ("
                    + downloadedBytes
                    + " of "
                    + expectedBytes
                    + " bytes received)."
            );
            this.downloadedBytes = downloadedBytes;
            this.expectedBytes = expectedBytes;
        }
    }

    static final class VerificationException extends Exception {
        VerificationException(String message) {
            super(message);
        }
    }
}
