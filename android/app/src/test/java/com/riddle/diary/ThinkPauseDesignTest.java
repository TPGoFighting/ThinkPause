package com.riddle.diary;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

public class ThinkPauseDesignTest {
    @Test
    public void matchesTheApprovedWarmPaperPalette() {
        assertEquals(0xFFF7F4EE, ThinkPauseDesign.WARM_PAPER);
        assertEquals(0xFF0D0D0D, ThinkPauseDesign.INK_BLACK);
        assertEquals(0xFF8A6A4F, ThinkPauseDesign.ORACLE_BROWN);
        assertEquals(0xFFE6E3DE, ThinkPauseDesign.SOFT_GRAY);
        assertEquals(0xFFE9D8B6, ThinkPauseDesign.ACCENT_SAND);
    }

    @Test
    public void reservesTouchTargetsAndRoundedCardsFromTheDesign() {
        assertEquals(48, ThinkPauseDesign.MIN_TOUCH_DP);
        assertEquals(16, ThinkPauseDesign.CARD_RADIUS_DP);
        assertEquals(28, ThinkPauseDesign.SHEET_RADIUS_DP);
        assertEquals(600, ThinkPauseDesign.TABLET_MIN_DP);
    }
}
