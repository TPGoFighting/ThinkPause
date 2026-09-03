package com.riddle.diary;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.util.AttributeSet;
import android.view.Choreographer;
import android.view.MotionEvent;
import android.view.SurfaceHolder;
import android.view.SurfaceView;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

/** The handwritten paper surface backed by the Rust core. */
public class DiaryView extends SurfaceView implements SurfaceHolder.Callback {
    private static final int SCREEN_W = 1620;
    private static final int SCREEN_H = 2160;
    private static final int NO_POINTER = -1;
    private static final int SAMPLE_SIZE = 4;

    /** Notifies the containing screen after a completed writing operation changes state. */
    public interface WritingStateListener {
        void onWritingStateChanged(boolean canUndo, boolean isEraserMode);
    }

    private final AppSettings settings;
    private final WritingInteractionState interactionState = new WritingInteractionState();
    private final List<StrokeOperation> completedOperations = new ArrayList<>();
    private SurfaceHolder holder;
    private Bitmap frameBitmap;
    private int[] framePixels;
    private Paint paint;
    private Choreographer choreographer;
    private Choreographer.FrameCallback frameCallback;
    private boolean frameCallbackScheduled;
    private volatile boolean running;
    private boolean surfaceReady;
    private int activePointerId = NO_POINTER;
    private StrokeOperation activeOperation;
    private WritingStateListener writingStateListener;

    static {
        System.loadLibrary("riddle_core");
    }

    public DiaryView(Context context) {
        super(context);
        settings = new AppSettings(context);
        init();
    }

    public DiaryView(Context context, AttributeSet attrs) {
        super(context, attrs);
        settings = new AppSettings(context);
        init();
    }

    private void init() {
        holder = getHolder();
        holder.addCallback(this);
        // Keep the drawing surface below ordinary Views so ThinkPause controls stay tappable.
        setZOrderOnTop(false);
        setFocusable(true);
        setFocusableInTouchMode(true);
        setContentDescription("手写纸张。默认书写；开启橡皮后可擦除笔迹。");
        frameBitmap = Bitmap.createBitmap(SCREEN_W, SCREEN_H, Bitmap.Config.ARGB_8888);
        framePixels = new int[SCREEN_W * SCREEN_H];
        paint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
        choreographer = Choreographer.getInstance();
        frameCallback = new Choreographer.FrameCallback() {
            @Override
            public void doFrame(long frameTimeNanos) {
                frameCallbackScheduled = false;
                if (!running) {
                    return;
                }
                if (nativeStep()) {
                    drawFrame();
                }
                scheduleNextFrame();
            }
        };
    }

    @Override
    public void surfaceCreated(SurfaceHolder ignored) {
        surfaceReady = true;
        createNativePageFromHistory();
        drawFrame();
    }

    @Override
    public void surfaceChanged(SurfaceHolder ignored, int format, int width, int height) {}

    @Override
    public void surfaceDestroyed(SurfaceHolder ignored) {
        surfaceReady = false;
        cancelActiveOperation();
        stop();
    }

    public void start() {
        if (running) {
            return;
        }
        running = true;
        scheduleNextFrame();
    }

    public void stop() {
        running = false;
        if (frameCallbackScheduled) {
            choreographer.removeFrameCallback(frameCallback);
            frameCallbackScheduled = false;
        }
    }

    /** Starts a blank page and applies settings changed while the old page was open. */
    public void newPage() {
        completedOperations.clear();
        interactionState.clearHistory();
        activeOperation = null;
        activePointerId = NO_POINTER;
        if (surfaceReady) {
            recreatePage();
        }
        notifyWritingStateChanged();
    }

    /** Rebuilds the current paper without its most recent completed writing or erasing operation. */
    public boolean undoLastOperation() {
        if (!interactionState.undoLastOperation()) {
            return false;
        }
        completedOperations.remove(completedOperations.size() - 1);
        if (surfaceReady) {
            recreatePage();
        }
        notifyWritingStateChanged();
        return true;
    }

    public boolean canUndo() {
        return interactionState.canUndo();
    }

    /** Number of completed pen/eraser operations currently visible on this page. */
    public int getCompletedOperationCount() {
        return completedOperations.size();
    }

    /**
     * Re-renders the recorded pen operations only for the explicit local-save action.
     * SurfaceView frames are compositor-owned on Android and are not reliable archive input.
     * The caller writes the resulting PNG into JournalRepository's encrypted, no-backup storage.
     */
    public byte[] capturePagePng() throws IOException {
        Bitmap snapshot = Bitmap.createBitmap(SCREEN_W, SCREEN_H, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(snapshot);
        canvas.drawColor(ThinkPauseDesign.WARM_PAPER);
        Paint ink = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.DITHER_FLAG);
        ink.setStyle(Paint.Style.STROKE);
        ink.setStrokeCap(Paint.Cap.ROUND);
        ink.setStrokeJoin(Paint.Join.ROUND);
        for (StrokeOperation operation : completedOperations) {
            operation.drawOn(canvas, ink);
        }
        ByteArrayOutputStream output = new ByteArrayOutputStream();
        if (!snapshot.compress(Bitmap.CompressFormat.PNG, 100, output)) {
            snapshot.recycle();
            throw new IOException("Could not encode local page preview");
        }
        snapshot.recycle();
        return output.toByteArray();
    }

    public boolean isEraserMode() {
        return interactionState.isEraserMode();
    }

    /** Enables or disables the visible eraser tool. A physical stylus eraser also works. */
    public void setEraserMode(boolean isEraserMode) {
        interactionState.setEraserMode(isEraserMode);
        notifyWritingStateChanged();
    }

    public void setWritingStateListener(WritingStateListener listener) {
        writingStateListener = listener;
        notifyWritingStateChanged();
    }

    public boolean isCloudReady() {
        return settings.isCloudReady();
    }

    private void recreatePage() {
        boolean restart = running;
        stop();
        createNativePageFromHistory();
        drawFrame();
        if (restart) {
            start();
        }
    }

    private void createNativePageFromHistory() {
        configureAndCreatePage();
        for (StrokeOperation operation : completedOperations) {
            operation.replay();
        }
        if (!completedOperations.isEmpty()) {
            nativeStep();
        }
    }

    private void configureAndCreatePage() {
        boolean cloudReady = settings.isCloudReady();
        nativeConfigure(
                cloudReady ? settings.getApiKey() : "",
                cloudReady ? settings.getBaseUrl() : "",
                cloudReady ? settings.getModel() : "",
                cloudReady,
                settings.getReplyLanguage(),
                settings.getReplyLength());
        nativeInit(SCREEN_W, SCREEN_H);
    }

    private void drawFrame() {
        if (!holder.getSurface().isValid() || getWidth() == 0 || getHeight() == 0) {
            return;
        }
        nativeGetFrame(framePixels, framePixels.length);
        frameBitmap.setPixels(framePixels, 0, SCREEN_W, 0, 0, SCREEN_W, SCREEN_H);
        Canvas canvas = holder.lockCanvas();
        if (canvas == null) {
            return;
        }
        canvas.drawBitmap(frameBitmap, null,
                new android.graphics.Rect(0, 0, getWidth(), getHeight()), paint);
        holder.unlockCanvasAndPost(canvas);
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                startOperation(event, event.getActionIndex());
                break;
            case MotionEvent.ACTION_MOVE:
                appendActiveSample(event, true);
                break;
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_POINTER_UP:
                finishOperation(event, event.getActionIndex());
                break;
            case MotionEvent.ACTION_CANCEL:
                cancelActiveOperation();
                break;
            default:
                break;
        }
        return true;
    }

    private void startOperation(MotionEvent event, int pointerIndex) {
        if (activePointerId != NO_POINTER) {
            return;
        }
        activePointerId = event.getPointerId(pointerIndex);
        requestUnbufferedDispatch(event);
        boolean deviceEraser = event.getToolType(pointerIndex) == MotionEvent.TOOL_TYPE_ERASER;
        activeOperation = new StrokeOperation(interactionState.selectedTool(deviceEraser));
        appendSample(event, pointerIndex, true);
    }

    private void appendActiveSample(MotionEvent event, boolean touching) {
        if (activeOperation == null) {
            return;
        }
        int pointerIndex = event.findPointerIndex(activePointerId);
        if (pointerIndex >= 0) {
            appendHistoricalSamples(event, pointerIndex);
            appendSample(event, pointerIndex, touching);
        }
    }

    private void finishOperation(MotionEvent event, int pointerIndex) {
        if (activeOperation == null || event.getPointerId(pointerIndex) != activePointerId) {
            return;
        }
        appendHistoricalSamples(event, pointerIndex);
        appendSample(event, pointerIndex, false);
        completedOperations.add(activeOperation);
        interactionState.recordCompletedOperation();
        activeOperation = null;
        activePointerId = NO_POINTER;
        notifyWritingStateChanged();
    }

    private void cancelActiveOperation() {
        if (activeOperation == null) {
            return;
        }
        activeOperation = null;
        activePointerId = NO_POINTER;
        // Android documents ACTION_CANCEL as invalidating the active motion set. Rebuild to remove it.
        if (surfaceReady) {
            recreatePage();
        }
    }

    private void appendSample(MotionEvent event, int pointerIndex, boolean touching) {
        appendSample(event, pointerIndex, touching, -1);
    }

    private void appendHistoricalSamples(MotionEvent event, int pointerIndex) {
        for (int historyIndex = 0; historyIndex < event.getHistorySize(); historyIndex++) {
            appendSample(event, pointerIndex, true, historyIndex);
        }
    }

    private void appendSample(MotionEvent event, int pointerIndex, boolean touching, int historyIndex) {
        float rawX = historyIndex >= 0
                ? event.getHistoricalX(pointerIndex, historyIndex) : event.getX(pointerIndex);
        float rawY = historyIndex >= 0
                ? event.getHistoricalY(pointerIndex, historyIndex) : event.getY(pointerIndex);
        float rawPressure = historyIndex >= 0
                ? event.getHistoricalPressure(pointerIndex, historyIndex) : event.getPressure(pointerIndex);
        int x = scaleX(rawX);
        int y = scaleY(rawY);
        int pressure = normalizePressure(rawPressure);
        activeOperation.add(x, y, pressure, touching ? 1 : 0);
        nativeFeedPen(x, y, pressure, touching ? 1 : 0, activeOperation.tool());
    }

    private int scaleX(float x) {
        return (int) (x * SCREEN_W / Math.max(1, getWidth()));
    }

    private int scaleY(float y) {
        return (int) (y * SCREEN_H / Math.max(1, getHeight()));
    }

    private int normalizePressure(float pressure) {
        return Math.max(0, Math.min(4096, (int) (pressure * 4096f)));
    }

    private void scheduleNextFrame() {
        if (!running || frameCallbackScheduled) {
            return;
        }
        frameCallbackScheduled = true;
        choreographer.postFrameCallback(frameCallback);
    }

    private void notifyWritingStateChanged() {
        if (writingStateListener != null) {
            writingStateListener.onWritingStateChanged(
                    interactionState.canUndo(), interactionState.isEraserMode());
        }
    }

    private static final class StrokeOperation {
        private int[] samples = new int[64 * SAMPLE_SIZE];
        private int sampleCount;
        private final int tool;

        StrokeOperation(int tool) {
            this.tool = tool;
        }

        void add(int x, int y, int pressure, int touching) {
            int offset = sampleCount * SAMPLE_SIZE;
            ensureCapacity(offset + SAMPLE_SIZE);
            samples[offset] = x;
            samples[offset + 1] = y;
            samples[offset + 2] = pressure;
            samples[offset + 3] = touching;
            sampleCount++;
        }

        int tool() {
            return tool;
        }

        void replay() {
            for (int i = 0; i < sampleCount * SAMPLE_SIZE; i += SAMPLE_SIZE) {
                nativeFeedPen(samples[i], samples[i + 1], samples[i + 2], samples[i + 3], tool);
            }
        }

        void drawOn(Canvas canvas, Paint paint) {
            if (sampleCount == 0) {
                return;
            }
            paint.setColor(tool == WritingInteractionState.ERASER
                    ? ThinkPauseDesign.WARM_PAPER : ThinkPauseDesign.INK_BLACK);
            paint.setStyle(Paint.Style.STROKE);
            for (int index = 1; index < sampleCount; index++) {
                int previous = (index - 1) * SAMPLE_SIZE;
                int current = index * SAMPLE_SIZE;
                float pressure = samples[current + 2] / 4096f;
                paint.setStrokeWidth(Math.max(6f, 9f + pressure * 10f));
                canvas.drawLine(samples[previous], samples[previous + 1],
                        samples[current], samples[current + 1], paint);
            }
            if (sampleCount == 1) {
                float pressure = samples[2] / 4096f;
                paint.setStyle(Paint.Style.FILL);
                canvas.drawCircle(samples[0], samples[1], Math.max(3f, 4.5f + pressure * 5f), paint);
                paint.setStyle(Paint.Style.STROKE);
            }
        }

        private void ensureCapacity(int required) {
            if (required <= samples.length) {
                return;
            }
            int[] expanded = new int[samples.length * 2];
            System.arraycopy(samples, 0, expanded, 0, samples.length);
            samples = expanded;
        }
    }

    private static native int nativeInit(int w, int h);
    private static native void nativeConfigure(
            String key, String base, String model, boolean enabled,
            String replyLanguage, String replyLength);
    private static native void nativeFeedPen(int x, int y, int pressure, int touching, int tool);
    private static native boolean nativeStep();
    private static native void nativeGetFrame(int[] out, int len);
}
