package com.riddle.diary;

import android.app.Activity;
import android.app.Dialog;
import android.content.Intent;
import android.graphics.Color;
import android.graphics.drawable.ColorDrawable;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;

import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;

/** ThinkPause's Chinese-first handwriting screen and its privacy entry sheet. */
public class DiaryActivity extends Activity {
    private DiaryView diaryView;
    private TextView localStatus;
    private TextView undoAction;
    private TextView eraserAction;
    private LinearLayout header;
    private LinearLayout tools;
    private int lastSavedOperationCount = -1;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
        getWindow().setStatusBarColor(Color.TRANSPARENT);
        getWindow().setNavigationBarColor(Color.TRANSPARENT);
        buildWritingScreen();
        if (!new AppSettings(this).hasSeenPrivacyNotice()) {
            showPrivacySheet();
        }
    }

    @Override
    protected void onPause() {
        super.onPause();
        diaryView.stop();
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (diaryView != null) {
            diaryView.start();
            updateCloudStatus();
        }
    }

    private void buildWritingScreen() {
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(ThinkPauseDesign.WARM_PAPER);
        boolean tablet = ThinkPauseDesign.isTablet(this);

        diaryView = new DiaryView(this);
        diaryView.setWritingStateListener(this::updateWritingTools);
        FrameLayout.LayoutParams paper = new FrameLayout.LayoutParams(-1, -1);
        paper.setMargins(dp(20), dp(72), tablet ? dp(304) : dp(20), dp(102));
        root.addView(diaryView, paper);

        if (tablet) {
            addTabletRail(root);
        }
        addWritingHeader(root);
        addWritingTools(root);
        ViewCompat.setOnApplyWindowInsetsListener(root, (view, insets) -> {
            Insets bars = insets.getInsets(
                    WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout());
            header.setPadding(dp(16) + bars.left, bars.top, dp(16) + bars.right, 0);
            tools.setPadding(dp(38) + bars.left, 0, dp(38) + bars.right, bars.bottom);
            FrameLayout.LayoutParams toolLayout = (FrameLayout.LayoutParams) tools.getLayoutParams();
            toolLayout.height = dp(92) + bars.bottom;
            tools.setLayoutParams(toolLayout);
            return insets;
        });
        setContentView(root);
    }

    private void addWritingHeader(FrameLayout root) {
        header = new LinearLayout(this);
        header.setGravity(Gravity.CENTER_VERTICAL);
        header.setPadding(dp(16), 0, dp(16), 0);

        TextView journal = ThinkPauseDesign.text(header, "‹", 34, ThinkPauseDesign.INK_BLACK, false);
        journal.setGravity(Gravity.CENTER);
        journal.setContentDescription("打开日记库");
        journal.setOnClickListener(view -> openJournal());
        header.addView(journal, new LinearLayout.LayoutParams(dp(48), dp(56)));

        TextView date = ThinkPauseDesign.text(
                header,
                new SimpleDateFormat("yyyy年M月d日", Locale.CHINA).format(new Date()),
                14,
                ThinkPauseDesign.INK_BLACK,
                false);
        date.setGravity(Gravity.CENTER);
        header.addView(date, new LinearLayout.LayoutParams(0, dp(56), 1));

        localStatus = ThinkPauseDesign.text(header, "☁  本地", 13, ThinkPauseDesign.INK_BLACK, false);
        localStatus.setGravity(Gravity.CENTER);
        localStatus.setOnClickListener(view -> openSettings());
        header.addView(localStatus, new LinearLayout.LayoutParams(dp(82), dp(56)));

        TextView settings = ThinkPauseDesign.text(header, "⚙", 22, ThinkPauseDesign.INK_BLACK, false);
        settings.setGravity(Gravity.CENTER);
        settings.setContentDescription("打开设置");
        settings.setOnClickListener(view -> openSettings());
        header.addView(settings, new LinearLayout.LayoutParams(dp(48), dp(56)));

        root.addView(header, new FrameLayout.LayoutParams(-1, dp(64), Gravity.TOP));
    }

    private void addWritingTools(FrameLayout root) {
        tools = new LinearLayout(this);
        tools.setGravity(Gravity.CENTER);
        tools.setPadding(dp(38), 0, dp(38), 0);
        undoAction = addTool("↶", "撤销", "撤销最后一次书写或擦除", view -> undoLastOperation());
        eraserAction = addTool("⌫", "橡皮", "开启橡皮擦", view -> toggleEraser());
        addTool("⌑", "保存", "将当前页保存到本地日记", view -> saveCurrentPage());
        addTool("▣", "清空", "清空当前页", view -> showClearConfirmation());
        root.addView(tools, new FrameLayout.LayoutParams(-1, dp(92), Gravity.BOTTOM));
        updateWritingTools(diaryView.canUndo(), diaryView.isEraserMode());
    }

    private TextView addTool(String icon, String label, String description, View.OnClickListener click) {
        LinearLayout item = new LinearLayout(this);
        item.setOrientation(LinearLayout.VERTICAL);
        item.setGravity(Gravity.CENTER);

        TextView round = ThinkPauseDesign.tap(
                item, icon, 22, ThinkPauseDesign.INK_BLACK, Color.WHITE, dp(24));
        round.setElevation(dp(2));
        round.setContentDescription(description);
        round.setOnClickListener(click);
        item.addView(round, new LinearLayout.LayoutParams(dp(48), dp(48)));

        TextView name = ThinkPauseDesign.text(item, label, 10, ThinkPauseDesign.INK_BLACK, false);
        name.setGravity(Gravity.CENTER);
        item.addView(name, new LinearLayout.LayoutParams(dp(72), dp(22)));
        tools.addView(item, new LinearLayout.LayoutParams(0, -1, 1));
        return round;
    }

    private void undoLastOperation() {
        if (!diaryView.undoLastOperation()) {
            Toast.makeText(this, "暂无可撤销的笔迹", Toast.LENGTH_SHORT).show();
        }
    }

    private void toggleEraser() {
        boolean enableEraser = !diaryView.isEraserMode();
        diaryView.setEraserMode(enableEraser);
        Toast.makeText(this, enableEraser ? "已开启橡皮擦" : "已切换为书写", Toast.LENGTH_SHORT).show();
    }

    /** Saves only after an explicit user action; the encrypted repository never receives cloud credentials. */
    private void saveCurrentPage() {
        AppSettings appSettings = new AppSettings(this);
        if (!appSettings.isSaveHistory()) {
            Toast.makeText(this, "已在设置中关闭“保存日记”。", Toast.LENGTH_SHORT).show();
            return;
        }
        int operationCount = diaryView.getCompletedOperationCount();
        if (operationCount == 0) {
            Toast.makeText(this, "写下一些内容后再保存吧。", Toast.LENGTH_SHORT).show();
            return;
        }
        if (operationCount == lastSavedOperationCount) {
            Toast.makeText(this, "当前版本已保存到日记。", Toast.LENGTH_SHORT).show();
            return;
        }
        try {
            String preview = "加密手写页 · 已记录 " + operationCount + " 次笔迹操作";
            JournalRepository.open(this).saveWithPage(
                    JournalEntry.createNow(preview, ""), diaryView.capturePagePng());
            lastSavedOperationCount = operationCount;
            Toast.makeText(this, "已加密保存到本地日记。", Toast.LENGTH_SHORT).show();
        } catch (JournalStorageException | java.io.IOException exception) {
            // Keep the failure message generic: storage errors must not expose journal content.
            Toast.makeText(this, "暂时无法保存本地日记，请稍后重试。", Toast.LENGTH_SHORT).show();
        }
    }

    private void updateWritingTools(boolean canUndo, boolean isEraserMode) {
        if (undoAction != null) {
            undoAction.setAlpha(canUndo ? 1f : .45f);
            undoAction.setContentDescription(canUndo ? "撤销最后一次书写或擦除" : "暂无可撤销的笔迹");
        }
        if (eraserAction != null) {
            eraserAction.setBackground(ThinkPauseDesign.shape(
                    isEraserMode ? ThinkPauseDesign.ACCENT_SAND : Color.WHITE, dp(24)));
            eraserAction.setContentDescription(isEraserMode ? "关闭橡皮擦并切换为书写" : "开启橡皮擦");
        }
    }

    private void showClearConfirmation() {
        Dialog dialog = new Dialog(this);
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        LinearLayout sheet = new LinearLayout(this);
        sheet.setOrientation(LinearLayout.VERTICAL);
        sheet.setPadding(dp(28), dp(18), dp(28), dp(24));
        sheet.setBackground(ThinkPauseDesign.shape(Color.WHITE, dp(ThinkPauseDesign.SHEET_RADIUS_DP)));

        TextView handle = ThinkPauseDesign.text(sheet, "━", 30, ThinkPauseDesign.SOFT_GRAY, false);
        handle.setGravity(Gravity.CENTER);
        sheet.addView(handle, new LinearLayout.LayoutParams(-1, dp(24)));
        TextView title = ThinkPauseDesign.text(sheet, "清空当前页？", 20, ThinkPauseDesign.INK_BLACK, true);
        title.setGravity(Gravity.CENTER);
        sheet.addView(title, new LinearLayout.LayoutParams(-1, dp(48)));
        TextView detail = ThinkPauseDesign.text(
                sheet, "这会清除本页尚未保存的笔迹，且无法撤销。", 13, ThinkPauseDesign.INK_BLACK, false);
        detail.setGravity(Gravity.CENTER);
        sheet.addView(detail, new LinearLayout.LayoutParams(-1, dp(48)));

        TextView clear = ThinkPauseDesign.tap(sheet, "清空页面", 14, Color.WHITE, ThinkPauseDesign.INK_BLACK, dp(24));
        clear.setContentDescription("确认清空当前页");
        clear.setOnClickListener(view -> {
            diaryView.newPage();
            lastSavedOperationCount = -1;
            dialog.dismiss();
            Toast.makeText(this, "已清空当前页", Toast.LENGTH_SHORT).show();
        });
        addSheetAction(sheet, clear, 0, 16, 0, 8);

        TextView cancel = ThinkPauseDesign.tap(sheet, "取消", 14, ThinkPauseDesign.ORACLE_BROWN, Color.WHITE, dp(24));
        cancel.setBackground(ThinkPauseDesign.outline(ThinkPauseDesign.ORACLE_BROWN, dp(24), dp(1)));
        cancel.setContentDescription("取消清空");
        cancel.setOnClickListener(view -> dialog.dismiss());
        addSheetAction(sheet, cancel, 0, 0, 0, 0);
        showBottomSheet(dialog, sheet, true);
    }

    private void addTabletRail(FrameLayout root) {
        LinearLayout rail = new LinearLayout(this);
        rail.setOrientation(LinearLayout.VERTICAL);
        rail.setPadding(dp(20), dp(24), dp(20), dp(20));
        rail.setBackground(ThinkPauseDesign.shape(Color.WHITE, dp(ThinkPauseDesign.CARD_RADIUS_DP)));

        TextView brand = ThinkPauseDesign.text(rail, "TP  ThinkPause", 20, ThinkPauseDesign.INK_BLACK, true);
        rail.addView(brand, new LinearLayout.LayoutParams(-1, dp(54)));
        TextView promise = ThinkPauseDesign.text(rail, "写下此刻。\n停一停，等一句回应。", 13, ThinkPauseDesign.ORACLE_BROWN, false);
        rail.addView(promise, new LinearLayout.LayoutParams(-1, dp(64)));
        railItem(rail, "✎  书写", "当前：书写页", view -> {});
        railItem(rail, "▤  日记", "打开日记库", view -> openJournal());
        railItem(rail, "⚙  设置", "打开设置", view -> openSettings());
        TextView spacer = new TextView(this);
        rail.addView(spacer, new LinearLayout.LayoutParams(-1, 0, 1));
        TextView oracle = ThinkPauseDesign.text(rail, "☁  仅本地\n你的页面只保留在设备中。", 12, ThinkPauseDesign.ORACLE_BROWN, false);
        oracle.setPadding(dp(14), dp(14), dp(14), dp(14));
        oracle.setBackground(ThinkPauseDesign.shape(ThinkPauseDesign.WARM_PAPER, dp(12)));
        rail.addView(oracle, new LinearLayout.LayoutParams(-1, -2));
        FrameLayout.LayoutParams layout = new FrameLayout.LayoutParams(dp(272), -1, Gravity.RIGHT);
        layout.setMargins(0, dp(82), dp(16), dp(24));
        root.addView(rail, layout);
    }

    private void railItem(LinearLayout rail, String label, String description, View.OnClickListener listener) {
        TextView item = ThinkPauseDesign.tap(
                rail, label, 14, ThinkPauseDesign.INK_BLACK, Color.TRANSPARENT, dp(12));
        item.setGravity(Gravity.CENTER_VERTICAL);
        item.setPadding(dp(12), 0, 0, 0);
        item.setContentDescription(description);
        item.setOnClickListener(listener);
        LinearLayout.LayoutParams layout = new LinearLayout.LayoutParams(-1, dp(48));
        ThinkPauseDesign.margin(layout, 0, dp(4), 0, dp(4), rail);
        rail.addView(item, layout);
    }

    private void showPrivacySheet() {
        Dialog dialog = new Dialog(this);
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        LinearLayout sheet = new LinearLayout(this);
        sheet.setOrientation(LinearLayout.VERTICAL);
        sheet.setPadding(dp(28), dp(16), dp(28), dp(24));
        sheet.setBackground(ThinkPauseDesign.shape(Color.WHITE, dp(ThinkPauseDesign.SHEET_RADIUS_DP)));

        TextView handle = ThinkPauseDesign.text(sheet, "━", 30, ThinkPauseDesign.SOFT_GRAY, false);
        handle.setGravity(Gravity.CENTER);
        sheet.addView(handle, new LinearLayout.LayoutParams(-1, dp(24)));
        TextView crest = ThinkPauseDesign.text(sheet, "♡", 30, ThinkPauseDesign.ORACLE_BROWN, true);
        crest.setGravity(Gravity.CENTER);
        sheet.addView(crest, new LinearLayout.LayoutParams(-1, dp(48)));
        TextView title = ThinkPauseDesign.text(sheet, "你的隐私，由你决定。", 19, ThinkPauseDesign.INK_BLACK, true);
        title.setGravity(Gravity.CENTER);
        sheet.addView(title, new LinearLayout.LayoutParams(-1, dp(44)));
        addPrivacyRow(sheet, "▯", "手写内容会留在本机，直到你选择启用神谕。");
        addPrivacyRow(sheet, "☁", "启用后，当前页图片和你选择的上下文可能会发送至云端模型。");
        addPrivacyRow(sheet, "♙", "你始终可以掌控处理方式，并随时切回仅本地。");

        TextView enable = ThinkPauseDesign.tap(sheet, "配置并启用神谕", 14, Color.WHITE, ThinkPauseDesign.INK_BLACK, dp(24));
        enable.setContentDescription("查看并配置云端神谕");
        enable.setOnClickListener(view -> {
            new AppSettings(this).setPrivacyNoticeSeen();
            dialog.dismiss();
            openSettings();
        });
        addSheetAction(sheet, enable, 0, 14, 0, 8);

        TextView local = ThinkPauseDesign.tap(sheet, "仅本地使用", 14, ThinkPauseDesign.ORACLE_BROWN, Color.WHITE, dp(24));
        local.setBackground(ThinkPauseDesign.outline(ThinkPauseDesign.ORACLE_BROWN, dp(24), dp(1)));
        local.setContentDescription("仅在本地书写，不启用云端神谕");
        local.setOnClickListener(view -> {
            new AppSettings(this).setPrivacyNoticeSeen();
            dialog.dismiss();
        });
        addSheetAction(sheet, local, 0, 0, 0, 8);

        TextView policy = ThinkPauseDesign.text(sheet, "隐私政策", 13, ThinkPauseDesign.ORACLE_BROWN, false);
        policy.setGravity(Gravity.CENTER);
        sheet.addView(policy, new LinearLayout.LayoutParams(-1, dp(36)));
        showBottomSheet(dialog, sheet, false);
    }

    private void addPrivacyRow(LinearLayout sheet, String icon, String copy) {
        LinearLayout row = new LinearLayout(this);
        row.setGravity(Gravity.CENTER_VERTICAL);
        TextView mark = ThinkPauseDesign.text(row, icon, 23, ThinkPauseDesign.INK_BLACK, false);
        row.addView(mark, new LinearLayout.LayoutParams(dp(44), dp(62)));
        TextView text = ThinkPauseDesign.text(row, copy, 12, ThinkPauseDesign.INK_BLACK, false);
        text.setGravity(Gravity.CENTER_VERTICAL);
        row.addView(text, new LinearLayout.LayoutParams(0, dp(62), 1));
        sheet.addView(row);
    }

    private void addSheetAction(LinearLayout parent, View child, int left, int top, int right, int bottom) {
        LinearLayout.LayoutParams layout = new LinearLayout.LayoutParams(-1, dp(48));
        ThinkPauseDesign.margin(layout, left, top, right, bottom, parent);
        parent.addView(child, layout);
    }

    private void showBottomSheet(Dialog dialog, LinearLayout sheet, boolean canCancelOutside) {
        dialog.setContentView(sheet);
        dialog.setCanceledOnTouchOutside(canCancelOutside);
        dialog.show();
        Window window = dialog.getWindow();
        if (window != null) {
            window.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
            window.setLayout(-1, -2);
            window.setGravity(Gravity.BOTTOM);
            window.setDimAmount(.35f);
            window.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
        }
    }

    private void updateCloudStatus() {
        boolean cloudReady = diaryView.isCloudReady();
        localStatus.setText(cloudReady ? "☁  云端" : "☁  本地");
        localStatus.setContentDescription(cloudReady ? "当前使用云端神谕，打开设置" : "当前仅本地处理，打开设置");
    }

    private void openJournal() {
        startActivity(new Intent(this, JournalActivity.class));
    }

    private void openSettings() {
        startActivity(new Intent(this, SettingsActivity.class));
    }

    private int dp(int value) {
        return ThinkPauseDesign.dp(getWindow().getDecorView(), value);
    }
}
