package com.riddle.diary;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class WritingInteractionStateTest {
    @Test
    public void selectedTool_manualEraserModeUsesEraser() {
        WritingInteractionState state = new WritingInteractionState();

        state.setEraserMode(true);

        assertEquals(WritingInteractionState.ERASER, state.selectedTool(false));
    }

    @Test
    public void selectedTool_stylusEraserAlwaysUsesEraser() {
        WritingInteractionState state = new WritingInteractionState();

        assertEquals(WritingInteractionState.ERASER, state.selectedTool(true));
    }

    @Test
    public void undo_completedOperationRemovesOnlyLastOperation() {
        WritingInteractionState state = new WritingInteractionState();
        state.recordCompletedOperation();
        state.recordCompletedOperation();

        assertTrue(state.undoLastOperation());
        assertEquals(1, state.completedOperationCount());
        assertTrue(state.canUndo());
    }

    @Test
    public void undo_emptyPageReturnsFalse() {
        WritingInteractionState state = new WritingInteractionState();

        assertFalse(state.undoLastOperation());
    }

    @Test
    public void clear_resetsHistoryAndKeepsCurrentToolChoice() {
        WritingInteractionState state = new WritingInteractionState();
        state.setEraserMode(true);
        state.recordCompletedOperation();

        state.clearHistory();

        assertFalse(state.canUndo());
        assertTrue(state.isEraserMode());
    }
}
