package cn.preflite.conflua;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import org.junit.Test;

public final class AppUpdateManagerTest {

    @Test
    public void verifyDownloadedByteCountFlagsTruncatedContentLengthAsInterrupted()
        throws Exception {
        try {
            AppUpdateManager.verifyDownloadedByteCount(512L, 2048L, 2048L);
            fail("Expected IncompleteDownloadException");
        } catch (AppUpdateManager.IncompleteDownloadException ex) {
            assertEquals(512L, ex.downloadedBytes);
            assertEquals(2048L, ex.expectedBytes);
        }
    }

    @Test
    public void verifyDownloadedByteCountFlagsTruncatedUnknownContentLengthAsInterrupted()
        throws Exception {
        try {
            AppUpdateManager.verifyDownloadedByteCount(512L, -1L, 2048L);
            fail("Expected IncompleteDownloadException");
        } catch (AppUpdateManager.IncompleteDownloadException ex) {
            assertEquals(512L, ex.downloadedBytes);
            assertEquals(2048L, ex.expectedBytes);
        }
    }

    @Test
    public void verifyDownloadedByteCountFlagsCompleteSizeMismatchAsVerificationFailure()
        throws Exception {
        try {
            AppUpdateManager.verifyDownloadedByteCount(1024L, 1024L, 2048L);
            fail("Expected VerificationException");
        } catch (AppUpdateManager.VerificationException ex) {
            assertTrue(ex.getMessage().contains("1024"));
            assertTrue(ex.getMessage().contains("2048"));
        }
    }

    @Test
    public void verifyDownloadedByteCountAcceptsMatchingByteCount() throws Exception {
        AppUpdateManager.verifyDownloadedByteCount(2048L, 2048L, 2048L);
    }
}
