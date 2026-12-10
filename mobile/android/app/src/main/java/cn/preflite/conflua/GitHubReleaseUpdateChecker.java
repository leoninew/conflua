package cn.preflite.conflua;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.SocketTimeoutException;
import java.net.URI;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Pure JVM GitHub Release checker and parser for Android signed APK assets.
 */
final class GitHubReleaseUpdateChecker {

    static final String GITHUB_REPO = "leoninew/conflua";
    static final String LATEST_RELEASE_URL =
        "https://api.github.com/repos/" + GITHUB_REPO + "/releases/latest";
    static final String RELEASES_LIST_URL =
        "https://api.github.com/repos/" + GITHUB_REPO + "/releases?per_page=10";

    static final int DEFAULT_CONNECT_TIMEOUT_MS = 10_000;
    static final int DEFAULT_READ_TIMEOUT_MS = 15_000;
    static final int MAX_JSON_BYTES = 2 * 1024 * 1024;
    static final int MAX_SHA256_BYTES = 8 * 1024;
    static final int MAX_RELEASE_NOTES_LENGTH = 2000;

    static final String ERROR_RATE_LIMITED = "rate_limited";
    static final String ERROR_HTTP = "http_error";
    static final String ERROR_TIMEOUT = "timeout";
    static final String ERROR_NETWORK = "network_error";
    static final String ERROR_PARSE = "invalid_response";

    private static final Pattern SEMVER =
        Pattern.compile("^v?(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)$");
    private static final Pattern SHA256_HEX = Pattern.compile("\\b([0-9a-fA-F]{64})\\b");

    interface UrlOpener {
        HttpURLConnection open(URL url) throws IOException;
    }

    static final class ReleaseCandidate {
        final String version;
        final long versionCode;
        final String releaseTag;
        final String releaseName;
        final String releaseUrl;
        final String releaseNotes;
        final String publishedAt;
        final String assetName;
        final String downloadUrl;
        final long assetSize;
        final String expectedSha256;
        final String sha256Url;

        ReleaseCandidate(
            String version,
            long versionCode,
            String releaseTag,
            String releaseName,
            String releaseUrl,
            String releaseNotes,
            String publishedAt,
            String assetName,
            String downloadUrl,
            long assetSize,
            String expectedSha256,
            String sha256Url
        ) {
            this.version = version;
            this.versionCode = versionCode;
            this.releaseTag = releaseTag;
            this.releaseName = releaseName;
            this.releaseUrl = releaseUrl;
            this.releaseNotes = releaseNotes;
            this.publishedAt = publishedAt;
            this.assetName = assetName;
            this.downloadUrl = downloadUrl;
            this.assetSize = assetSize;
            this.expectedSha256 = expectedSha256;
            this.sha256Url = sha256Url;
        }
    }

    static final class CheckResult {
        final boolean ok;
        final ReleaseCandidate candidate;
        final String errorCode;
        final String errorMessage;

        private CheckResult(
            boolean ok,
            ReleaseCandidate candidate,
            String errorCode,
            String errorMessage
        ) {
            this.ok = ok;
            this.candidate = candidate;
            this.errorCode = errorCode;
            this.errorMessage = errorMessage;
        }

        static CheckResult success(ReleaseCandidate candidate) {
            return new CheckResult(true, candidate, null, null);
        }

        static CheckResult failure(String errorCode, String errorMessage) {
            return new CheckResult(false, null, errorCode, errorMessage);
        }
    }

    private final UrlOpener opener;
    private final int connectTimeoutMs;
    private final int readTimeoutMs;

    GitHubReleaseUpdateChecker() {
        this(
            url -> (HttpURLConnection) url.openConnection(),
            DEFAULT_CONNECT_TIMEOUT_MS,
            DEFAULT_READ_TIMEOUT_MS
        );
    }

    GitHubReleaseUpdateChecker(UrlOpener opener, int connectTimeoutMs, int readTimeoutMs) {
        this.opener = opener;
        this.connectTimeoutMs = connectTimeoutMs;
        this.readTimeoutMs = readTimeoutMs;
    }

    static int[] parseSemver(String raw) {
        if (raw == null) {
            return null;
        }
        Matcher matcher = SEMVER.matcher(raw.trim());
        if (!matcher.matches()) {
            return null;
        }
        try {
            return new int[] {
                Integer.parseInt(matcher.group(1)),
                Integer.parseInt(matcher.group(2)),
                Integer.parseInt(matcher.group(3)),
            };
        } catch (NumberFormatException error) {
            return null;
        }
    }

    static long computeVersionCode(int[] semver) {
        if (semver == null || semver.length != 3) {
            return 0L;
        }
        long code = (long) semver[0] * 1_000_000L + (long) semver[1] * 1_000L + semver[2];
        return Math.max(1L, code);
    }

    static int compareSemver(int[] left, int[] right) {
        if (left == null && right == null) return 0;
        if (left == null) return -1;
        if (right == null) return 1;
        for (int i = 0; i < 3; i++) {
            int diff = Integer.compare(left[i], right[i]);
            if (diff != 0) {
                return diff;
            }
        }
        return 0;
    }

    static boolean isNewerVersion(
        String latestVersion,
        long latestVersionCode,
        String currentVersion,
        long currentVersionCode
    ) {
        int[] latest = parseSemver(latestVersion);
        int[] current = parseSemver(currentVersion);
        if (latest != null && current != null) {
            return compareSemver(latest, current) > 0;
        }
        return latestVersionCode > 0 && currentVersionCode > 0 && latestVersionCode > currentVersionCode;
    }

    static String parseSha256Text(String raw) {
        if (raw == null) {
            return null;
        }
        Matcher matcher = SHA256_HEX.matcher(raw.trim());
        return matcher.find() ? matcher.group(1).toLowerCase(Locale.ROOT) : null;
    }

    static String parseAssetDigest(Object rawDigest) {
        if (!(rawDigest instanceof String text)) {
            return null;
        }
        String trimmed = text.trim();
        if (trimmed.toLowerCase(Locale.ROOT).startsWith("sha256:")) {
            return parseSha256Text(trimmed.substring(7));
        }
        return null;
    }

    static boolean isTrustedGitHubUrl(String rawUrl) {
        if (rawUrl == null || rawUrl.trim().isEmpty()) {
            return false;
        }
        try {
            URI uri = URI.create(rawUrl.trim());
            String scheme = uri.getScheme();
            String host = uri.getHost();
            if (scheme == null || !"https".equalsIgnoreCase(scheme) || host == null || host.isEmpty()) {
                return false;
            }
            String lower = host.toLowerCase(Locale.ROOT);
            while (lower.endsWith(".")) {
                lower = lower.substring(0, lower.length() - 1);
            }
            return "api.github.com".equals(lower)
                || "github.com".equals(lower)
                || "githubusercontent.com".equals(lower)
                || lower.endsWith(".githubusercontent.com");
        } catch (IllegalArgumentException error) {
            return false;
        }
    }

    static ReleaseCandidate extractAndroidReleaseCandidate(Map<String, Object> release) {
        if (release == null) {
            return null;
        }
        if (Boolean.TRUE.equals(release.get("draft")) || Boolean.TRUE.equals(release.get("prerelease"))) {
            return null;
        }
        String tag = asNonEmptyString(release.get("tag_name"));
        int[] semver = parseSemver(tag);
        if (tag == null || semver == null) {
            return null;
        }
        String version = semver[0] + "." + semver[1] + "." + semver[2];
        String expectedApkName = "conflua-" + version + "-android.apk";
        String expectedShaName = expectedApkName + ".sha256";

        Object assetsRaw = release.get("assets");
        if (!(assetsRaw instanceof List<?> assets)) {
            return null;
        }

        Map<String, Object> matchedAsset = null;
        String shaUrl = null;
        for (Object item : assets) {
            if (!(item instanceof Map<?, ?> rawMap)) {
                continue;
            }
            @SuppressWarnings("unchecked")
            Map<String, Object> asset = (Map<String, Object>) rawMap;
            String name = asNonEmptyString(asset.get("name"));
            if (expectedApkName.equals(name)) {
                matchedAsset = asset;
            } else if (expectedShaName.equals(name)) {
                String candidateShaUrl = asNonEmptyString(asset.get("browser_download_url"));
                if (isTrustedGitHubUrl(candidateShaUrl)) {
                    shaUrl = candidateShaUrl;
                }
            }
        }

        if (matchedAsset == null) {
            return null;
        }
        String downloadUrl = asNonEmptyString(matchedAsset.get("browser_download_url"));
        if (!isTrustedGitHubUrl(downloadUrl)) {
            return null;
        }

        long assetSize = asPositiveLong(matchedAsset.get("size"));
        String releaseUrl = asNonEmptyString(release.get("html_url"));
        if (!isTrustedGitHubUrl(releaseUrl)) {
            releaseUrl = "https://github.com/" + GITHUB_REPO + "/releases/tag/" + tag;
        }
        String releaseName = asNonEmptyString(release.get("name"));
        if (releaseName == null) {
            releaseName = tag;
        }
        String publishedAt = asNonEmptyString(release.get("published_at"));
        String notes = trimReleaseNotes(asNonEmptyString(release.get("body")));
        String expectedSha256 = parseAssetDigest(matchedAsset.get("digest"));

        return new ReleaseCandidate(
            version,
            computeVersionCode(semver),
            tag,
            releaseName,
            releaseUrl,
            notes,
            publishedAt,
            expectedApkName,
            downloadUrl,
            assetSize,
            expectedSha256,
            shaUrl
        );
    }

    static ReleaseCandidate selectLatestFromReleasesJson(String json) {
        List<Object> list = SimpleJson.parseArray(json);
        if (list == null) {
            return null;
        }
        ReleaseCandidate best = null;
        int[] bestSemver = null;
        for (Object item : list) {
            if (!(item instanceof Map<?, ?> rawMap)) {
                continue;
            }
            @SuppressWarnings("unchecked")
            Map<String, Object> map = (Map<String, Object>) rawMap;
            ReleaseCandidate candidate = extractAndroidReleaseCandidate(map);
            if (candidate == null) {
                continue;
            }
            int[] semver = parseSemver(candidate.version);
            if (semver != null && (bestSemver == null || compareSemver(semver, bestSemver) > 0)) {
                best = candidate;
                bestSemver = semver;
            }
        }
        return best;
    }

    CheckResult fetchLatestRelease(String userAgentVersion) {
        String userAgent = "Conflua-Android/" + (userAgentVersion != null ? userAgentVersion : "0.0.0");
        HttpResponse latestResp = getText(LATEST_RELEASE_URL, userAgent, "application/vnd.github+json", MAX_JSON_BYTES);
        if (latestResp.errorCode != null && latestResp.statusCode != 404) {
            return CheckResult.failure(latestResp.errorCode, latestResp.errorMessage);
        }
        if (latestResp.errorCode == null && latestResp.body != null) {
            Map<String, Object> latestObj = SimpleJson.parseObject(latestResp.body);
            if (latestObj != null) {
                ReleaseCandidate candidate = extractAndroidReleaseCandidate(latestObj);
                if (candidate != null) {
                    return CheckResult.success(candidate);
                }
            }
        }

        HttpResponse listResp = getText(RELEASES_LIST_URL, userAgent, "application/vnd.github+json", MAX_JSON_BYTES);
        if (listResp.errorCode != null) {
            return CheckResult.failure(listResp.errorCode, listResp.errorMessage);
        }
        if (listResp.body == null) {
            return CheckResult.failure(ERROR_PARSE, "Empty GitHub releases response");
        }
        List<Object> parsedList = SimpleJson.parseArray(listResp.body);
        if (parsedList == null) {
            return CheckResult.failure(ERROR_PARSE, "Invalid GitHub releases JSON");
        }
        return CheckResult.success(selectLatestFromReleasesJson(listResp.body));
    }

    String fetchOptionalSha256(String shaUrl, String userAgentVersion) {
        if (!isTrustedGitHubUrl(shaUrl)) {
            return null;
        }
        String userAgent = "Conflua-Android/" + (userAgentVersion != null ? userAgentVersion : "0.0.0");
        HttpResponse resp = getText(shaUrl, userAgent, "text/plain,*/*", MAX_SHA256_BYTES);
        if (resp.errorCode != null || resp.body == null) {
            return null;
        }
        return parseSha256Text(resp.body);
    }

    private static final class HttpResponse {
        final int statusCode;
        final String body;
        final String errorCode;
        final String errorMessage;

        HttpResponse(int statusCode, String body, String errorCode, String errorMessage) {
            this.statusCode = statusCode;
            this.body = body;
            this.errorCode = errorCode;
            this.errorMessage = errorMessage;
        }
    }

    private HttpResponse getText(String initialUrl, String userAgent, String accept, int maxBytes) {
        String currentUrl = initialUrl;
        for (int redirects = 0; redirects < 6; redirects++) {
            if (!isTrustedGitHubUrl(currentUrl)) {
                return new HttpResponse(0, null, ERROR_NETWORK, "Untrusted GitHub URL");
            }
            HttpURLConnection conn = null;
            try {
                conn = opener.open(new URL(currentUrl));
                conn.setInstanceFollowRedirects(false);
                conn.setUseCaches(false);
                conn.setConnectTimeout(connectTimeoutMs);
                conn.setReadTimeout(readTimeoutMs);
                conn.setRequestMethod("GET");
                conn.setRequestProperty("Accept", accept);
                conn.setRequestProperty("User-Agent", userAgent);

                int status = conn.getResponseCode();
                if (status == 301 || status == 302 || status == 303 || status == 307 || status == 308) {
                    String location = conn.getHeaderField("Location");
                    if (location == null || location.trim().isEmpty()) {
                        return new HttpResponse(status, null, ERROR_HTTP, "Redirect missing Location header");
                    }
                    currentUrl = URI.create(currentUrl).resolve(location.trim()).toString();
                    continue;
                }
                if (status == 403 || status == 429) {
                    return new HttpResponse(status, null, ERROR_RATE_LIMITED, "GitHub API rate limit reached (HTTP " + status + ")");
                }
                if (status < 200 || status >= 300) {
                    return new HttpResponse(status, null, ERROR_HTTP, "GitHub returned HTTP " + status);
                }
                String body = readStreamLimited(conn.getInputStream(), maxBytes);
                return new HttpResponse(status, body, null, null);
            } catch (SocketTimeoutException timeout) {
                return new HttpResponse(0, null, ERROR_TIMEOUT, "Timed out connecting to GitHub");
            } catch (IOException ioError) {
                String msg = ioError.getMessage();
                return new HttpResponse(
                    0,
                    null,
                    ERROR_NETWORK,
                    msg != null && !msg.trim().isEmpty() ? msg.trim() : "Network error"
                );
            } finally {
                if (conn != null) {
                    conn.disconnect();
                }
            }
        }
        return new HttpResponse(0, null, ERROR_NETWORK, "Too many redirects");
    }

    private static String readStreamLimited(InputStream input, int maxBytes) throws IOException {
        try (InputStream stream = input; ByteArrayOutputStream out = new ByteArrayOutputStream()) {
            byte[] buffer = new byte[8192];
            int total = 0;
            int read;
            while ((read = stream.read(buffer)) != -1) {
                total += read;
                if (total > maxBytes) {
                    throw new IOException("Response exceeded size limit");
                }
                out.write(buffer, 0, read);
            }
            return out.toString(StandardCharsets.UTF_8.name());
        }
    }

    private static String asNonEmptyString(Object value) {
        if (!(value instanceof String text)) {
            return null;
        }
        String trimmed = text.trim();
        return trimmed.isEmpty() ? null : trimmed;
    }

    private static long asPositiveLong(Object value) {
        if (value instanceof Number number) {
            long parsed = number.longValue();
            return parsed > 0 ? parsed : -1L;
        }
        return -1L;
    }

    private static String trimReleaseNotes(String notes) {
        if (notes == null) {
            return null;
        }
        if (notes.length() <= MAX_RELEASE_NOTES_LENGTH) {
            return notes;
        }
        return notes.substring(0, MAX_RELEASE_NOTES_LENGTH - 1).trim() + "…";
    }
}
