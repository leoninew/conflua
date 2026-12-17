package cn.preflite.conflua;

import android.Manifest;
import android.annotation.SuppressLint;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.PorterDuff;
import android.graphics.PorterDuffXfermode;
import android.graphics.RectF;
import android.graphics.SurfaceTexture;
import android.graphics.drawable.GradientDrawable;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CameraMetadata;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.media.Image;
import android.media.ImageReader;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Size;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.Surface;
import android.view.TextureView;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.activity.EdgeToEdge;
import androidx.appcompat.app.AppCompatActivity;
import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;
import java.nio.ByteBuffer;
import java.util.Arrays;
import java.util.concurrent.atomic.AtomicBoolean;

public class QrScannerActivity extends AppCompatActivity {

    static final String EXTRA_SCANNED_ADDRESS = "cn.preflite.conflua.extra.SCANNED_ADDRESS";
    static final String EXTRA_SCAN_ERROR = "cn.preflite.conflua.extra.SCAN_ERROR";

    static final String ERROR_CAMERA_PERMISSION_DENIED = "camera_permission_denied";
    static final String ERROR_CAMERA_UNAVAILABLE = "camera_unavailable";

    private static final long DECODE_THROTTLE_MS = 150L;
    private static final long INVALID_CODE_COOLDOWN_MS = 2000L;

    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private final Object cameraLock = new Object();
    private final AtomicBoolean scanCompleted = new AtomicBoolean(false);

    private TextureView previewView;
    private TextView invalidNoticeView;
    private TextView torchButton;
    private LinearLayout topBar;
    private LinearLayout bottomContainer;

    private HandlerThread cameraThread;
    private Handler cameraHandler;
    private CameraDevice cameraDevice;
    private CameraCaptureSession captureSession;
    private CaptureRequest.Builder previewRequestBuilder;
    private ImageReader imageReader;

    private String cameraId;
    private Size previewSize;
    private Size analysisSize;
    private int sensorOrientation;
    private boolean hasFlashUnit;
    private boolean supportsContinuousAf;
    private boolean torchEnabled;
    private boolean isClosing;

    private long lastDecodeAtMs;
    private long lastInvalidNoticeAtMs;
    private final Runnable hideInvalidNoticeRunnable = () -> {
        if (invalidNoticeView != null) {
            invalidNoticeView.setVisibility(View.GONE);
        }
    };

    private final TextureView.SurfaceTextureListener surfaceTextureListener =
        new TextureView.SurfaceTextureListener() {
            @Override
            public void onSurfaceTextureAvailable(SurfaceTexture surface, int width, int height) {
                openCameraIfReady(width, height);
            }

            @Override
            public void onSurfaceTextureSizeChanged(SurfaceTexture surface, int width, int height) {
                configureTransform(width, height);
            }

            @Override
            public boolean onSurfaceTextureDestroyed(SurfaceTexture surface) {
                return true;
            }

            @Override
            public void onSurfaceTextureUpdated(SurfaceTexture surface) {}
        };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        EdgeToEdge.enable(this);
        super.onCreate(savedInstanceState);

        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            finishWithError(ERROR_CAMERA_PERMISSION_DENIED);
            return;
        }

        WindowInsetsControllerCompat controller = WindowCompat.getInsetsController(
            getWindow(),
            getWindow().getDecorView()
        );
        if (controller != null) {
            controller.setAppearanceLightStatusBars(false);
            controller.setAppearanceLightNavigationBars(false);
        }

        setContentView(buildContentView());
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            finishWithError(ERROR_CAMERA_PERMISSION_DENIED);
            return;
        }
        startBackgroundThread();
        if (previewView != null && previewView.isAvailable()) {
            openCameraIfReady(previewView.getWidth(), previewView.getHeight());
        } else if (previewView != null) {
            previewView.setSurfaceTextureListener(surfaceTextureListener);
        }
    }

    @Override
    protected void onPause() {
        closeCamera();
        stopBackgroundThread();
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        mainHandler.removeCallbacks(hideInvalidNoticeRunnable);
        closeCamera();
        stopBackgroundThread();
        super.onDestroy();
    }

    private View buildContentView() {
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(Color.BLACK);

        previewView = new TextureView(this);
        root.addView(
            previewView,
            new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        );

        ViewfinderOverlayView overlay = new ViewfinderOverlayView(this);
        root.addView(
            overlay,
            new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        );

        topBar = new LinearLayout(this);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        int hPad = dpToPx(16);
        int topBasePad = dpToPx(12);
        topBar.setPadding(hPad, topBasePad, hPad, dpToPx(12));

        TextView closeButton = buildPillButton(getString(R.string.qr_scanner_close));
        closeButton.setContentDescription(getString(R.string.qr_scanner_close));
        closeButton.setOnClickListener(v -> {
            setResult(RESULT_CANCELED);
            finish();
        });
        topBar.addView(closeButton);

        TextView titleView = new TextView(this);
        titleView.setText(R.string.qr_scanner_title);
        titleView.setTextColor(Color.WHITE);
        titleView.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
        titleView.setGravity(Gravity.CENTER);
        titleView.setSingleLine(true);
        LinearLayout.LayoutParams titleParams = new LinearLayout.LayoutParams(
            0,
            ViewGroup.LayoutParams.WRAP_CONTENT,
            1f
        );
        titleParams.setMarginStart(dpToPx(8));
        titleParams.setMarginEnd(dpToPx(8));
        topBar.addView(titleView, titleParams);

        torchButton = buildPillButton(getString(R.string.qr_scanner_torch_on));
        torchButton.setVisibility(View.INVISIBLE);
        torchButton.setOnClickListener(v -> toggleTorch());
        topBar.addView(torchButton);

        FrameLayout.LayoutParams topBarParams = new FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
            Gravity.TOP
        );
        root.addView(topBar, topBarParams);

        bottomContainer = new LinearLayout(this);
        bottomContainer.setOrientation(LinearLayout.VERTICAL);
        bottomContainer.setGravity(Gravity.CENTER_HORIZONTAL);
        int bottomBasePad = dpToPx(28);
        bottomContainer.setPadding(dpToPx(24), dpToPx(12), dpToPx(24), bottomBasePad);

        invalidNoticeView = new TextView(this);
        invalidNoticeView.setText(R.string.qr_scanner_invalid_code);
        invalidNoticeView.setTextColor(Color.WHITE);
        invalidNoticeView.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        invalidNoticeView.setGravity(Gravity.CENTER);
        invalidNoticeView.setPadding(dpToPx(14), dpToPx(8), dpToPx(14), dpToPx(8));
        GradientDrawable noticeBg = new GradientDrawable();
        noticeBg.setColor(0xD9B91C1C);
        noticeBg.setCornerRadius(dpToPx(8));
        invalidNoticeView.setBackground(noticeBg);
        invalidNoticeView.setVisibility(View.GONE);
        LinearLayout.LayoutParams noticeParams = new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        );
        noticeParams.bottomMargin = dpToPx(12);
        bottomContainer.addView(invalidNoticeView, noticeParams);

        TextView hintView = new TextView(this);
        hintView.setText(R.string.qr_scanner_hint);
        hintView.setTextColor(0xE6FFFFFF);
        hintView.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        hintView.setGravity(Gravity.CENTER);
        bottomContainer.addView(hintView);

        FrameLayout.LayoutParams bottomParams = new FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
            Gravity.BOTTOM
        );
        root.addView(bottomContainer, bottomParams);

        ViewCompat.setOnApplyWindowInsetsListener(root, (view, windowInsets) -> {
            Insets bars = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars());
            topBar.setPadding(hPad + bars.left, topBasePad + bars.top, hPad + bars.right, dpToPx(12));
            bottomContainer.setPadding(
                dpToPx(24) + bars.left,
                dpToPx(12),
                dpToPx(24) + bars.right,
                bottomBasePad + bars.bottom
            );
            return windowInsets;
        });

        return root;
    }

    private TextView buildPillButton(String label) {
        TextView button = new TextView(this);
        button.setText(label);
        button.setTextColor(Color.WHITE);
        button.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        button.setGravity(Gravity.CENTER);
        button.setMinHeight(dpToPx(36));
        button.setPadding(dpToPx(12), dpToPx(6), dpToPx(12), dpToPx(6));
        GradientDrawable bg = new GradientDrawable();
        bg.setColor(0x66000000);
        bg.setCornerRadius(dpToPx(18));
        bg.setStroke(dpToPx(1), 0x4DFFFFFF);
        button.setBackground(bg);
        return button;
    }

    private void startBackgroundThread() {
        if (cameraThread != null) {
            return;
        }
        cameraThread = new HandlerThread("conflua-qr-camera");
        cameraThread.start();
        cameraHandler = new Handler(cameraThread.getLooper());
    }

    private void stopBackgroundThread() {
        if (cameraThread == null) {
            return;
        }
        cameraThread.quitSafely();
        try {
            cameraThread.join(500);
        } catch (InterruptedException ignored) {
            Thread.currentThread().interrupt();
        }
        cameraThread = null;
        cameraHandler = null;
    }

    @SuppressLint("MissingPermission")
    private void openCameraIfReady(int viewWidth, int viewHeight) {
        if (scanCompleted.get() || isFinishing() || isDestroyed()) {
            return;
        }
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            finishWithError(ERROR_CAMERA_PERMISSION_DENIED);
            return;
        }
        CameraManager manager = (CameraManager) getSystemService(Context.CAMERA_SERVICE);
        if (manager == null) {
            finishWithError(ERROR_CAMERA_UNAVAILABLE);
            return;
        }
        try {
            if (!setupCameraOutputs(manager, viewWidth, viewHeight)) {
                finishWithError(ERROR_CAMERA_UNAVAILABLE);
                return;
            }
            configureTransform(viewWidth, viewHeight);
            updateTorchButtonState();
            synchronized (cameraLock) {
                if (cameraDevice != null) {
                    return;
                }
                isClosing = false;
                manager.openCamera(cameraId, cameraStateCallback, cameraHandler);
            }
        } catch (CameraAccessException | SecurityException | IllegalArgumentException error) {
            finishWithError(ERROR_CAMERA_UNAVAILABLE);
        }
    }

    private boolean setupCameraOutputs(CameraManager manager, int viewWidth, int viewHeight)
        throws CameraAccessException {
        String[] ids = manager.getCameraIdList();
        if (ids == null || ids.length == 0) {
            return false;
        }
        String chosenId = null;
        CameraCharacteristics chosenChars = null;
        for (String id : ids) {
            CameraCharacteristics chars = manager.getCameraCharacteristics(id);
            Integer facing = chars.get(CameraCharacteristics.LENS_FACING);
            if (facing != null && facing == CameraCharacteristics.LENS_FACING_BACK) {
                chosenId = id;
                chosenChars = chars;
                break;
            }
        }
        if (chosenId == null) {
            chosenId = ids[0];
            chosenChars = manager.getCameraCharacteristics(chosenId);
        }
        StreamConfigurationMap map = chosenChars.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
        if (map == null) {
            return false;
        }
        Size[] previewSizes = map.getOutputSizes(SurfaceTexture.class);
        Size[] yuvSizes = map.getOutputSizes(android.graphics.ImageFormat.YUV_420_888);
        if (previewSizes == null || previewSizes.length == 0 || yuvSizes == null || yuvSizes.length == 0) {
            return false;
        }

        cameraId = chosenId;
        Integer orientation = chosenChars.get(CameraCharacteristics.SENSOR_ORIENTATION);
        sensorOrientation = orientation != null ? orientation : 90;
        Boolean flashAvailable = chosenChars.get(CameraCharacteristics.FLASH_INFO_AVAILABLE);
        hasFlashUnit = Boolean.TRUE.equals(flashAvailable);
        supportsContinuousAf = supportsAfMode(
            chosenChars.get(CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES),
            CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE
        );
        previewSize = choosePreviewSize(previewSizes, viewWidth, viewHeight);
        analysisSize = chooseAnalysisSize(yuvSizes);
        return previewSize != null && analysisSize != null;
    }

    private final CameraDevice.StateCallback cameraStateCallback = new CameraDevice.StateCallback() {
        @Override
        public void onOpened(CameraDevice camera) {
            synchronized (cameraLock) {
                if (isClosing || isFinishing() || isDestroyed() || scanCompleted.get()) {
                    camera.close();
                    return;
                }
                cameraDevice = camera;
                createCameraPreviewSession();
            }
        }

        @Override
        public void onDisconnected(CameraDevice camera) {
            synchronized (cameraLock) {
                camera.close();
                if (cameraDevice == camera) {
                    cameraDevice = null;
                }
            }
        }

        @Override
        public void onError(CameraDevice camera, int error) {
            synchronized (cameraLock) {
                camera.close();
                if (cameraDevice == camera) {
                    cameraDevice = null;
                }
            }
            mainHandler.post(() -> finishWithError(ERROR_CAMERA_UNAVAILABLE));
        }
    };

    @SuppressWarnings("deprecation")
    private void createCameraPreviewSession() {
        if (cameraDevice == null || previewView == null || !previewView.isAvailable()) {
            return;
        }
        try {
            SurfaceTexture texture = previewView.getSurfaceTexture();
            if (texture == null) {
                mainHandler.post(() -> finishWithError(ERROR_CAMERA_UNAVAILABLE));
                return;
            }
            texture.setDefaultBufferSize(previewSize.getWidth(), previewSize.getHeight());
            Surface previewSurface = new Surface(texture);

            if (imageReader != null) {
                imageReader.close();
            }
            imageReader = ImageReader.newInstance(
                analysisSize.getWidth(),
                analysisSize.getHeight(),
                android.graphics.ImageFormat.YUV_420_888,
                2
            );
            imageReader.setOnImageAvailableListener(this::onImageAvailable, cameraHandler);
            Surface analysisSurface = imageReader.getSurface();

            previewRequestBuilder = cameraDevice.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
            previewRequestBuilder.addTarget(previewSurface);
            previewRequestBuilder.addTarget(analysisSurface);
            if (supportsContinuousAf) {
                previewRequestBuilder.set(
                    CaptureRequest.CONTROL_AF_MODE,
                    CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE
                );
            }
            if (hasFlashUnit) {
                previewRequestBuilder.set(
                    CaptureRequest.FLASH_MODE,
                    torchEnabled ? CaptureRequest.FLASH_MODE_TORCH : CaptureRequest.FLASH_MODE_OFF
                );
            }

            cameraDevice.createCaptureSession(
                Arrays.asList(previewSurface, analysisSurface),
                new CameraCaptureSession.StateCallback() {
                    @Override
                    public void onConfigured(CameraCaptureSession session) {
                        synchronized (cameraLock) {
                            if (cameraDevice == null || isClosing || scanCompleted.get()) {
                                session.close();
                                return;
                            }
                            captureSession = session;
                            try {
                                captureSession.setRepeatingRequest(
                                    previewRequestBuilder.build(),
                                    null,
                                    cameraHandler
                                );
                            } catch (CameraAccessException | IllegalStateException error) {
                                mainHandler.post(() -> finishWithError(ERROR_CAMERA_UNAVAILABLE));
                            }
                        }
                    }

                    @Override
                    public void onConfigureFailed(CameraCaptureSession session) {
                        mainHandler.post(() -> finishWithError(ERROR_CAMERA_UNAVAILABLE));
                    }
                },
                cameraHandler
            );
        } catch (CameraAccessException | IllegalStateException | SecurityException error) {
            mainHandler.post(() -> finishWithError(ERROR_CAMERA_UNAVAILABLE));
        }
    }

    private void onImageAvailable(ImageReader reader) {
        Image image = null;
        try {
            image = reader.acquireLatestImage();
            if (image == null) {
                return;
            }
            long now = SystemClock.elapsedRealtime();
            if (scanCompleted.get() || now - lastDecodeAtMs < DECODE_THROTTLE_MS) {
                return;
            }
            lastDecodeAtMs = now;
            byte[] yBytes = extractYPlane(image);
            if (yBytes == null) {
                return;
            }
            String decoded = QrPayloadParser.decodeLuminanceQr(
                yBytes,
                image.getWidth(),
                image.getHeight()
            );
            if (decoded == null) {
                return;
            }
            QrPayloadParser.ParseResult parsed = QrPayloadParser.parseScannedPayload(decoded);
            if (parsed.ok) {
                if (scanCompleted.compareAndSet(false, true)) {
                    mainHandler.post(() -> completeWithAddress(parsed.normalizedAddress));
                }
            } else if (now - lastInvalidNoticeAtMs >= INVALID_CODE_COOLDOWN_MS) {
                lastInvalidNoticeAtMs = now;
                mainHandler.post(this::showInvalidCodeNotice);
            }
        } catch (IllegalStateException ignored) {
            // ImageReader may already be closing.
        } finally {
            if (image != null) {
                image.close();
            }
        }
    }

    private void showInvalidCodeNotice() {
        if (isFinishing() || isDestroyed() || invalidNoticeView == null || scanCompleted.get()) {
            return;
        }
        invalidNoticeView.setVisibility(View.VISIBLE);
        mainHandler.removeCallbacks(hideInvalidNoticeRunnable);
        mainHandler.postDelayed(hideInvalidNoticeRunnable, INVALID_CODE_COOLDOWN_MS);
    }

    private void completeWithAddress(String normalizedAddress) {
        closeCamera();
        if (isFinishing() || isDestroyed()) {
            return;
        }
        Intent result = new Intent();
        result.putExtra(EXTRA_SCANNED_ADDRESS, normalizedAddress);
        setResult(RESULT_OK, result);
        finish();
    }

    private void finishWithError(String errorCode) {
        if (!scanCompleted.compareAndSet(false, true)) {
            return;
        }
        closeCamera();
        if (isFinishing() || isDestroyed()) {
            return;
        }
        Intent result = new Intent();
        result.putExtra(EXTRA_SCAN_ERROR, errorCode);
        setResult(RESULT_CANCELED, result);
        finish();
    }

    private void toggleTorch() {
        if (!hasFlashUnit) {
            return;
        }
        synchronized (cameraLock) {
            if (captureSession == null || previewRequestBuilder == null || cameraHandler == null) {
                return;
            }
            torchEnabled = !torchEnabled;
            updateTorchButtonState();
            previewRequestBuilder.set(
                CaptureRequest.FLASH_MODE,
                torchEnabled ? CaptureRequest.FLASH_MODE_TORCH : CaptureRequest.FLASH_MODE_OFF
            );
            try {
                captureSession.setRepeatingRequest(previewRequestBuilder.build(), null, cameraHandler);
            } catch (CameraAccessException | IllegalStateException ignored) {
                torchEnabled = !torchEnabled;
                updateTorchButtonState();
            }
        }
    }

    private void updateTorchButtonState() {
        if (torchButton == null) {
            return;
        }
        if (!hasFlashUnit) {
            torchButton.setVisibility(View.INVISIBLE);
            return;
        }
        torchButton.setVisibility(View.VISIBLE);
        int textRes = torchEnabled ? R.string.qr_scanner_torch_off : R.string.qr_scanner_torch_on;
        torchButton.setText(textRes);
        torchButton.setContentDescription(getString(textRes));
    }

    private void closeCamera() {
        synchronized (cameraLock) {
            isClosing = true;
            torchEnabled = false;
            if (captureSession != null) {
                try {
                    captureSession.close();
                } catch (IllegalStateException ignored) {
                    // Already closed.
                }
                captureSession = null;
            }
            if (cameraDevice != null) {
                cameraDevice.close();
                cameraDevice = null;
            }
            if (imageReader != null) {
                imageReader.close();
                imageReader = null;
            }
            previewRequestBuilder = null;
        }
    }

    private void configureTransform(int viewWidth, int viewHeight) {
        if (previewView == null || previewSize == null || viewWidth <= 0 || viewHeight <= 0) {
            return;
        }
        int rotation = currentDisplayRotation();
        boolean swapped = (rotation == Surface.ROTATION_0 || rotation == Surface.ROTATION_180)
            ? (sensorOrientation == 90 || sensorOrientation == 270)
            : (sensorOrientation == 0 || sensorOrientation == 180);
        int bufferWidth = swapped ? previewSize.getHeight() : previewSize.getWidth();
        int bufferHeight = swapped ? previewSize.getWidth() : previewSize.getHeight();
        float scale = Math.max((float) viewWidth / bufferWidth, (float) viewHeight / bufferHeight);
        float scaleX = (bufferWidth * scale) / viewWidth;
        float scaleY = (bufferHeight * scale) / viewHeight;

        Matrix matrix = new Matrix();
        matrix.setScale(scaleX, scaleY, viewWidth / 2f, viewHeight / 2f);
        if (rotation == Surface.ROTATION_90 || rotation == Surface.ROTATION_270) {
            matrix.postRotate(90f * (rotation - 2), viewWidth / 2f, viewHeight / 2f);
        } else if (rotation == Surface.ROTATION_180) {
            matrix.postRotate(180f, viewWidth / 2f, viewHeight / 2f);
        }
        previewView.setTransform(matrix);
    }

    @SuppressWarnings("deprecation")
    private int currentDisplayRotation() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && getDisplay() != null) {
            return getDisplay().getRotation();
        }
        return getWindowManager().getDefaultDisplay().getRotation();
    }

    private static boolean supportsAfMode(int[] modes, int targetMode) {
        if (modes == null) {
            return false;
        }
        for (int mode : modes) {
            if (mode == targetMode) {
                return true;
            }
        }
        return false;
    }

    private static Size choosePreviewSize(Size[] choices, int viewWidth, int viewHeight) {
        if (choices == null || choices.length == 0) {
            return null;
        }
        float targetRatio = viewWidth > 0 && viewHeight > 0
            ? Math.max(viewWidth, viewHeight) / (float) Math.min(viewWidth, viewHeight)
            : 16f / 9f;
        Size best = null;
        float bestDiff = Float.MAX_VALUE;
        for (Size option : choices) {
            if (option.getWidth() > 1920 || option.getHeight() > 1920) {
                continue;
            }
            float ratio = Math.max(option.getWidth(), option.getHeight())
                / (float) Math.min(option.getWidth(), option.getHeight());
            float diff = Math.abs(ratio - targetRatio);
            if (best == null || diff < bestDiff - 0.02f
                || (Math.abs(diff - bestDiff) <= 0.02f
                && option.getWidth() * option.getHeight() > best.getWidth() * best.getHeight())) {
                best = option;
                bestDiff = diff;
            }
        }
        return best != null ? best : choices[0];
    }

    private static Size chooseAnalysisSize(Size[] choices) {
        if (choices == null || choices.length == 0) {
            return null;
        }
        Size best = null;
        int bestDelta = Integer.MAX_VALUE;
        int targetPixels = 960 * 720;
        for (Size option : choices) {
            int w = option.getWidth();
            int h = option.getHeight();
            if (w < 480 || h < 480 || w > 1280 || h > 960) {
                continue;
            }
            int delta = Math.abs(w * h - targetPixels);
            if (best == null || delta < bestDelta) {
                best = option;
                bestDelta = delta;
            }
        }
        if (best != null) {
            return best;
        }
        for (Size option : choices) {
            if (option.getWidth() >= 480 && option.getHeight() >= 480) {
                return option;
            }
        }
        return choices[0];
    }

    private static byte[] extractYPlane(Image image) {
        Image.Plane[] planes = image.getPlanes();
        if (planes == null || planes.length == 0) {
            return null;
        }
        Image.Plane yPlane = planes[0];
        ByteBuffer buffer = yPlane.getBuffer();
        if (buffer == null) {
            return null;
        }
        int width = image.getWidth();
        int height = image.getHeight();
        int rowStride = yPlane.getRowStride();
        int pixelStride = yPlane.getPixelStride();
        byte[] out = new byte[width * height];
        ByteBuffer dup = buffer.duplicate();
        dup.rewind();
        if (pixelStride == 1 && rowStride == width && dup.remaining() >= out.length) {
            dup.get(out, 0, out.length);
            return out;
        }
        byte[] rowBuffer = new byte[rowStride];
        for (int row = 0; row < height; row++) {
            int offset = row * rowStride;
            if (offset >= dup.limit()) {
                break;
            }
            dup.position(offset);
            int toRead = Math.min(rowStride, dup.remaining());
            dup.get(rowBuffer, 0, toRead);
            int dstOffset = row * width;
            if (pixelStride == 1) {
                System.arraycopy(rowBuffer, 0, out, dstOffset, Math.min(width, toRead));
            } else {
                for (int col = 0; col < width; col++) {
                    int srcIdx = col * pixelStride;
                    if (srcIdx < toRead) {
                        out[dstOffset + col] = rowBuffer[srcIdx];
                    }
                }
            }
        }
        return out;
    }

    private int dpToPx(int dp) {
        return Math.round(
            TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_DIP,
                dp,
                getResources().getDisplayMetrics()
            )
        );
    }

    private static final class ViewfinderOverlayView extends View {
        private final Paint scrimPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint clearPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint borderPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint cornerPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final RectF frameRect = new RectF();

        ViewfinderOverlayView(Context context) {
            super(context);
            setLayerType(LAYER_TYPE_SOFTWARE, null);
            scrimPaint.setColor(0x88000000);
            clearPaint.setXfermode(new PorterDuffXfermode(PorterDuff.Mode.CLEAR));
            borderPaint.setStyle(Paint.Style.STROKE);
            borderPaint.setColor(0x4DFFFFFF);
            borderPaint.setStrokeWidth(dp(context, 1));
            cornerPaint.setStyle(Paint.Style.STROKE);
            cornerPaint.setColor(Color.WHITE);
            cornerPaint.setStrokeWidth(dp(context, 3));
            cornerPaint.setStrokeCap(Paint.Cap.ROUND);
        }

        @Override
        protected void onDraw(Canvas canvas) {
            super.onDraw(canvas);
            int w = getWidth();
            int h = getHeight();
            if (w <= 0 || h <= 0) {
                return;
            }
            float boxSize = Math.min(w * 0.68f, dp(getContext(), 260));
            float left = (w - boxSize) / 2f;
            float top = (h - boxSize) / 2f - dp(getContext(), 20);
            frameRect.set(left, top, left + boxSize, top + boxSize);
            float radius = dp(getContext(), 14);
            float cornerLen = dp(getContext(), 22);

            canvas.drawRect(0, 0, w, h, scrimPaint);
            canvas.drawRoundRect(frameRect, radius, radius, clearPaint);
            canvas.drawRoundRect(frameRect, radius, radius, borderPaint);

            // Top-left corner
            canvas.drawLine(left, top + cornerLen, left, top, cornerPaint);
            canvas.drawLine(left, top, left + cornerLen, top, cornerPaint);
            // Top-right corner
            float right = frameRect.right;
            canvas.drawLine(right - cornerLen, top, right, top, cornerPaint);
            canvas.drawLine(right, top, right, top + cornerLen, cornerPaint);
            // Bottom-left corner
            float bottom = frameRect.bottom;
            canvas.drawLine(left, bottom - cornerLen, left, bottom, cornerPaint);
            canvas.drawLine(left, bottom, left + cornerLen, bottom, cornerPaint);
            // Bottom-right corner
            canvas.drawLine(right - cornerLen, bottom, right, bottom, cornerPaint);
            canvas.drawLine(right, bottom, right, bottom - cornerLen, cornerPaint);
        }

        private static float dp(Context context, float value) {
            return TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_DIP,
                value,
                context.getResources().getDisplayMetrics()
            );
        }
    }
}
