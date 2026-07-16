package com.riddle.diary;

/**
 * Small, Android-free state holder for the writing controls.
 *
 * <p>The actual operation payload stays in {@link DiaryView}; this class keeps the control semantics
 * independently testable.</p>
 */
public final class WritingInteractionState {
    public static final int PEN = 0;
    public static final int ERASER = 1;

    private boolean eraserMode;
    private int completedOperationCount;

    public int selectedTool(boolean isDeviceEraser) {
        return isDeviceEraser || eraserMode ? ERASER : PEN;
    }

    public boolean isEraserMode() {
        return eraserMode;
    }

    public void setEraserMode(boolean isEraserMode) {
        eraserMode = isEraserMode;
    }

    public void recordCompletedOperation() {
        completedOperationCount++;
    }

    public boolean canUndo() {
        return completedOperationCount > 0;
    }

    public boolean undoLastOperation() {
        if (!canUndo()) {
            return false;
        }
        completedOperationCount--;
        return true;
    }

    public int completedOperationCount() {
        return completedOperationCount;
    }

    public void clearHistory() {
        completedOperationCount = 0;
    }
}
