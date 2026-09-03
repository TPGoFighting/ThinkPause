package com.riddle.diary;

import android.content.res.ColorStateList;
import android.content.Context;
import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Design-board tokens and small View factories shared by the four ThinkPause screens. */
public final class ThinkPauseDesign {
    public static final int WARM_PAPER = 0xFFF7F4EE;
    public static final int INK_BLACK = 0xFF0D0D0D;
    public static final int ORACLE_BROWN = 0xFF8A6A4F;
    public static final int SOFT_GRAY = 0xFFE6E3DE;
    public static final int ACCENT_SAND = 0xFFE9D8B6;
    public static final int MIN_TOUCH_DP = 48;
    public static final int CARD_RADIUS_DP = 16;
    public static final int SHEET_RADIUS_DP = 28;
    public static final int TABLET_MIN_DP = 600;

    private ThinkPauseDesign() {}

    public static int dp(View view, int value) { return (int) (value * view.getResources().getDisplayMetrics().density + .5f); }
    public static boolean isTablet(Context context) { return context.getResources().getConfiguration().smallestScreenWidthDp >= TABLET_MIN_DP; }
    public static GradientDrawable shape(int color, float radius) { GradientDrawable d = new GradientDrawable(); d.setColor(color); d.setCornerRadius(radius); return d; }
    public static GradientDrawable outline(int color, float radius, int stroke) { GradientDrawable d = shape(Color.TRANSPARENT, radius); d.setStroke(stroke, color); return d; }
    public static TextView text(View parent, String value, int size, int color, boolean bold) { TextView t = new TextView(parent.getContext()); t.setText(value); t.setTextSize(size); t.setTextColor(color); t.setGravity(Gravity.CENTER_VERTICAL); if (bold) t.setTypeface(null, 1); return t; }
    public static TextView tap(View parent, String value, int size, int color, int background, float radius) { TextView t = text(parent, value, size, color, true); t.setGravity(Gravity.CENTER); t.setMinHeight(dp(parent, MIN_TOUCH_DP)); t.setClickable(true); t.setFocusable(true); t.setBackground(shape(background, radius)); return t; }
    public static void margin(LinearLayout.LayoutParams lp, int left, int top, int right, int bottom, View view) { lp.setMargins(dp(view,left), dp(view,top), dp(view,right), dp(view,bottom)); }
}
