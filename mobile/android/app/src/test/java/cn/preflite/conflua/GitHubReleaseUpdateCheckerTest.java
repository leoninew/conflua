package cn.preflite.conflua;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.junit.Test;

public class GitHubReleaseUpdateCheckerTest {

    private static final class StubConnection extends HttpURLConnection {
        private final int statusCode;
        private final String body;
        private final Map<String, String> responseHeaders;

        StubConnection(URL url, int statusCode, String body, Map<String, String> headers) {
            super(url);
            this.statusCode = statusCode;
            this.body = body;
            this.responseHeaders = headers;
        }

        @Override
        public int getResponseCode() {
            return statusCode;
        }

        @Override
        public String getHeaderField(String name) {
            if (responseHeaders == null || name == null) {
                return null;
            }
            for (Map.Entry<String, String> entry : responseHeaders.entrySet()) {
                if (name.equalsIgnoreCase(entry.getKey())) {
                    return entry.getValue();
                }
            }
            return null;
        }

        @Override
        public InputStream getInputStream() {
            return new ByteArrayInputStream(
                (body != null ? body : "").getBytes(StandardCharsets.UTF_8)
            );
        }

        @Override
        public void disconnect() {}

        @Override
        public boolean usingProxy() {
            return false;
        }

        @Override
        public void connect() {}
    }

    @Test
    public void simpleJsonParsesNestedObjectsAndArrays() {
        String raw = "{\"tag_name\":\"v0.140.0\",\"draft\":false,\"assets\":[{\"name\":\"a.apk\",\"size\":123}]}";
        Map<String, Object> parsed = SimpleJson.parseObject(raw);
        assertNotNull(parsed);
        assertEquals("v0.140.0", parsed.get("tag_name"));
        assertEquals(Boolean.FALSE, parsed.get("draft"));
        assertTrue(parsed.get("assets") instanceof List<?>);
        List<?> assets = (List<?>) parsed.get("assets");
        assertEquals(1, assets.size());
        assertTrue(assets.get(0) instanceof Map<?, ?>);
        Map<?, ?> first = (Map<?, ?>) assets.get(0);
        assertEquals("a.apk", first.get("name"));
        assertEquals(123L, first.get("size"));
    }

    @Test
    public void semverAndVersionComparisonWork() {
        assertArrayEquals(new int[] { 0, 140, 0 }, GitHubReleaseUpdateChecker.parseSemver("v0.140.0"));
        assertArrayEquals(new int[] { 1, 2, 3 }, GitHubReleaseUpdateChecker.parseSemver("1.2.3"));
        assertNull(GitHubReleaseUpdateChecker.parseSemver("v0.140.0-beta.1"));
        assertEquals(140000L, GitHubReleaseUpdateChecker.computeVersionCode(new int[] { 0, 140, 0 }));

        assertTrue(GitHubReleaseUpdateChecker.isNewerVersion("0.140.0", 140000L, "0.139.0", 139000L));
        assertFalse(GitHubReleaseUpdateChecker.isNewerVersion("0.139.0", 139000L, "0.139.0", 139000L));
        assertFalse(GitHubReleaseUpdateChecker.isNewerVersion("0.138.9", 138009L, "0.139.0", 139000L));
        assertTrue(GitHubReleaseUpdateChecker.isNewerVersion("0.140.0", 140000L, "0.139.0-debug", 139000L));
        assertFalse(GitHubReleaseUpdateChecker.isNewerVersion("0.139.0", 139000L, "0.139.0-debug", 139000L));
        assertFalse(GitHubReleaseUpdateChecker.isNewerVersion("0.138.9", 138009L, "0.139.0-debug", 139000L));
    }

    @Test
    public void trustedGitHubUrlsAllowOnlyOfficialHttpsHosts() {
        assertTrue(GitHubReleaseUpdateChecker.isTrustedGitHubUrl(
            "https://api.github.com/repos/leoninew/conflua/releases/latest"
        ));
        assertTrue(GitHubReleaseUpdateChecker.isTrustedGitHubUrl(
            "https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-android.apk"
        ));
        assertTrue(GitHubReleaseUpdateChecker.isTrustedGitHubUrl(
            "https://objects.githubusercontent.com/github-production-release-asset/foo.apk"
        ));
        assertFalse(GitHubReleaseUpdateChecker.isTrustedGitHubUrl(
            "http://github.com/leoninew/conflua/releases/download/v0.140.0/a.apk"
        ));
        assertFalse(GitHubReleaseUpdateChecker.isTrustedGitHubUrl(
            "https://notgithub.com/conflua.apk"
        ));
    }

    @Test
    public void sha256AndDigestParsingWork() {
        String digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assertEquals(
            digest,
            GitHubReleaseUpdateChecker.parseSha256Text(digest.toUpperCase() + "  conflua-0.140.0-android.apk\n")
        );
        assertEquals(digest, GitHubReleaseUpdateChecker.parseAssetDigest("sha256:" + digest));
        assertNull(GitHubReleaseUpdateChecker.parseAssetDigest("md5:abc"));
    }

    @Test
    public void selectReleaseSkipsDraftPrereleaseAndDebugApk() {
        String digest = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        String releasesJson = "["
            + "{\"tag_name\":\"v0.142.0\",\"draft\":true,\"prerelease\":false,\"assets\":["
            + "{\"name\":\"conflua-0.142.0-android.apk\",\"browser_download_url\":\"https://github.com/leoninew/conflua/releases/download/v0.142.0/conflua-0.142.0-android.apk\",\"size\":100}"
            + "]},"
            + "{\"tag_name\":\"v0.141.0\",\"draft\":false,\"prerelease\":false,\"assets\":["
            + "{\"name\":\"conflua-0.141.0-android-debug.apk\",\"browser_download_url\":\"https://github.com/leoninew/conflua/releases/download/v0.141.0/conflua-0.141.0-android-debug.apk\",\"size\":100}"
            + "]},"
            + "{\"tag_name\":\"v0.140.0\",\"name\":\"Conflua v0.140.0\",\"draft\":false,\"prerelease\":false,"
            + "\"html_url\":\"https://github.com/leoninew/conflua/releases/tag/v0.140.0\","
            + "\"body\":\"Android update notes\",\"published_at\":\"2026-12-10T10:00:00Z\","
            + "\"assets\":["
            + "{\"name\":\"conflua-0.140.0-android.apk\",\"browser_download_url\":\"https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-android.apk\",\"size\":2048,\"digest\":\"sha256:" + digest + "\"},"
            + "{\"name\":\"conflua-0.140.0-android.apk.sha256\",\"browser_download_url\":\"https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-android.apk.sha256\",\"size\":96}"
            + "]}"
            + "]";

        GitHubReleaseUpdateChecker.ReleaseCandidate candidate =
            GitHubReleaseUpdateChecker.selectLatestFromReleasesJson(releasesJson);
        assertNotNull(candidate);
        assertEquals("0.140.0", candidate.version);
        assertEquals(140000L, candidate.versionCode);
        assertEquals("conflua-0.140.0-android.apk", candidate.assetName);
        assertEquals(2048L, candidate.assetSize);
        assertEquals(digest, candidate.expectedSha256);
        assertNotNull(candidate.sha256Url);
    }

    @Test
    public void fetchLatestFallsBackToReleaseListWhenLatestHasNoAndroidApk() {
        String latestWithoutApk = "{\"tag_name\":\"v0.141.0\",\"draft\":false,\"prerelease\":false,"
            + "\"assets\":[{\"name\":\"conflua-0.141.0-windows-x64.zip\",\"browser_download_url\":\"https://github.com/leoninew/conflua/releases/download/v0.141.0/conflua-0.141.0-windows-x64.zip\",\"size\":100}]}";
        String listWithApk = "["
            + latestWithoutApk + ","
            + "{\"tag_name\":\"v0.140.0\",\"draft\":false,\"prerelease\":false,"
            + "\"assets\":[{\"name\":\"conflua-0.140.0-android.apk\",\"browser_download_url\":\"https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-android.apk\",\"size\":512}]}"
            + "]";

        GitHubReleaseUpdateChecker checker = new GitHubReleaseUpdateChecker(
            url -> {
                String text = url.toString();
                if (text.endsWith("/releases/latest")) {
                    return new StubConnection(url, 200, latestWithoutApk, new HashMap<>());
                }
                if (text.contains("/releases?per_page=")) {
                    return new StubConnection(url, 200, listWithApk, new HashMap<>());
                }
                throw new IOException("Unexpected URL: " + text);
            },
            1000,
            1000
        );

        GitHubReleaseUpdateChecker.CheckResult result = checker.fetchLatestRelease("0.139.0");
        assertTrue(result.ok);
        assertNotNull(result.candidate);
        assertEquals("0.140.0", result.candidate.version);
    }

    @Test
    public void fetchLatestMapsRateLimitError() {
        GitHubReleaseUpdateChecker checker = new GitHubReleaseUpdateChecker(
            url -> new StubConnection(url, 403, "rate limit exceeded", new HashMap<>()),
            1000,
            1000
        );
        GitHubReleaseUpdateChecker.CheckResult result = checker.fetchLatestRelease("0.139.0");
        assertFalse(result.ok);
        assertEquals(GitHubReleaseUpdateChecker.ERROR_RATE_LIMITED, result.errorCode);
    }
}
