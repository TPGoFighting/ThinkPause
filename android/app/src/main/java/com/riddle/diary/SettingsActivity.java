package com.riddle.diary;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.Dialog;
import android.graphics.Color;
import android.graphics.drawable.ColorDrawable;
import android.os.Bundle;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

import java.io.IOException;
import java.security.GeneralSecurityException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Chinese-first settings for local journaling and an explicitly opt-in cloud oracle. */
public final class SettingsActivity extends Activity {
    private final ExecutorService connectionExecutor = Executors.newSingleThreadExecutor();
    private AppSettings settings;
    private TextView cloudValue;
    private TextView baseUrlValue;
    private TextView apiKeyValue;
    private TextView modelValue;
    private TextView connectionValue;
    private TextView replyLanguageValue;
    private TextView replyLengthValue;
    private TextView historyValue;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        settings = new AppSettings(this);
        build();
    }

    @Override
    protected void onDestroy() {
        connectionExecutor.shutdownNow();
        super.onDestroy();
    }

    private void build() {
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setBackgroundColor(ThinkPauseDesign.WARM_PAPER);

        LinearLayout viewport = new LinearLayout(this);
        viewport.setOrientation(LinearLayout.VERTICAL);
        viewport.setGravity(Gravity.CENTER_HORIZONTAL);
        scroll.addView(viewport, new ScrollView.LayoutParams(-1, -2));

        LinearLayout page = new LinearLayout(this);
        page.setOrientation(LinearLayout.VERTICAL);
        page.setPadding(dp(20), dp(18), dp(20), dp(32));
        int pageWidth = ThinkPauseDesign.isTablet(this) ? dp(720) : -1;
        viewport.addView(page, new LinearLayout.LayoutParams(pageWidth, -2));

        addTopBar(page);
        addOracleCard(page);
        addPrivacyCard(page);
        addAppearanceCard(page);
        setContentView(scroll);
    }

    private void addTopBar(LinearLayout page) {
        LinearLayout bar = new LinearLayout(this);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        TextView back = ThinkPauseDesign.text(bar, "‹", 34, ThinkPauseDesign.INK_BLACK, false);
        back.setGravity(Gravity.CENTER);
        back.setContentDescription("返回");
        back.setOnClickListener(view -> finish());
        bar.addView(back, new LinearLayout.LayoutParams(dp(48), dp(52)));
        TextView title = ThinkPauseDesign.text(bar, "设置", 17, ThinkPauseDesign.INK_BLACK, true);
        title.setGravity(Gravity.CENTER);
        bar.addView(title, new LinearLayout.LayoutParams(0, dp(52), 1));
        bar.addView(new TextView(this), new LinearLayout.LayoutParams(dp(48), dp(52)));
        page.addView(bar);
    }

    private void addOracleCard(LinearLayout page) {
        section(page, "神谕 · 云端配置");
        LinearLayout card = card(page);
        cloudValue = row(card, "启用云端神谕", "默认关闭；仅在您同意后发送内容", "", view -> toggleCloud());
        baseUrlValue = row(card, "Base URL", "OpenAI 兼容的 HTTPS 地址", "", view -> editBaseUrl());
        apiKeyValue = row(card, "API Key", "使用 Android Keystore 加密保存在此设备", "", view -> editApiKey());
        modelValue = row(card, "模型", "填写支持图片输入的模型 ID", "", view -> editModel());
        connectionValue = row(card, "测试连接", "请求 /models；不会上传手写内容", "", view -> confirmConnectionTest());
        replyLanguageValue = row(card, "回复语言", "神谕文字的默认语言", "", view -> chooseReplyLanguage());
        replyLengthValue = row(card, "回复长度", "控制神谕回信的篇幅", "", view -> chooseReplyLength());
        refreshValues();
    }

    private void addPrivacyCard(LinearLayout page) {
        section(page, "隐私与数据");
        LinearLayout card = card(page);
        historyValue = row(card, "保存日记", "关闭后不再新增本地历史记录", "", view -> toggleHistory());
        row(card, "云端数据说明", "云端神谕只在您启用后发送当前页", "查看", view -> showPrivacyExplanation());
        row(card, "清除所有本地数据", "包括加密 API Key、偏好与本地日记", "清除", view -> confirmClearAll());
        refreshValues();
    }

    private void addAppearanceCard(LinearLayout page) {
        section(page, "纸张与笔迹");
        LinearLayout card = card(page);
        row(card, "纸张纹理", "当前主题", "暖白纸", view -> showFixedSetting("纸张纹理", "当前版本使用暖白纸主题。"));
        row(card, "墨迹颜色", "当前主题", "墨黑", view -> showFixedSetting("墨迹颜色", "当前版本使用墨黑色笔迹。"));
        row(card, "动效", "当前主题", "轻柔", view -> showFixedSetting("动效", "当前版本使用轻柔的淡出动效。"));
    }

    private LinearLayout card(LinearLayout page) {
        LinearLayout card = new LinearLayout(this);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setPadding(dp(14), 0, dp(14), 0);
        card.setBackground(ThinkPauseDesign.shape(Color.WHITE, dp(ThinkPauseDesign.CARD_RADIUS_DP)));
        LinearLayout.LayoutParams layout = new LinearLayout.LayoutParams(-1, -2);
        ThinkPauseDesign.margin(layout, 0, 0, 0, 8, page);
        page.addView(card, layout);
        return card;
    }

    private TextView row(LinearLayout card, String label, String subtitle, String value, View.OnClickListener click) {
        LinearLayout row = new LinearLayout(this);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setMinimumHeight(dp(56));
        row.setClickable(true);
        row.setFocusable(true);
        row.setContentDescription(label);
        row.setOnClickListener(click);

        LinearLayout labels = new LinearLayout(this);
        labels.setOrientation(LinearLayout.VERTICAL);
        labels.setGravity(Gravity.CENTER_VERTICAL);
        labels.addView(ThinkPauseDesign.text(labels, label, 14, ThinkPauseDesign.INK_BLACK, false));
        TextView subtitleView = ThinkPauseDesign.text(labels, subtitle, 11, Color.DKGRAY, false);
        subtitleView.setMaxLines(2);
        labels.addView(subtitleView);
        row.addView(labels, new LinearLayout.LayoutParams(0, -2, 1));

        TextView valueView = ThinkPauseDesign.text(row, value + "   ›", 12, ThinkPauseDesign.ORACLE_BROWN, false);
        valueView.setGravity(Gravity.CENTER_VERTICAL | Gravity.RIGHT);
        valueView.setMaxLines(2);
        row.addView(valueView, new LinearLayout.LayoutParams(dp(152), dp(56)));
        card.addView(row, new LinearLayout.LayoutParams(-1, -2));
        return valueView;
    }

    private void section(LinearLayout page, String label) {
        TextView header = ThinkPauseDesign.text(page, label, 11, ThinkPauseDesign.ORACLE_BROWN, true);
        LinearLayout.LayoutParams layout = new LinearLayout.LayoutParams(-1, dp(32));
        ThinkPauseDesign.margin(layout, 0, 12, 0, 0, page);
        page.addView(header, layout);
    }

    private void refreshValues() {
        if (cloudValue != null) cloudValue.setText((settings.isCloudReady() ? "已启用" : "关闭") + "   ›");
        if (baseUrlValue != null) baseUrlValue.setText(shorten(settings.getBaseUrl()) + "   ›");
        if (apiKeyValue != null) apiKeyValue.setText(settings.getMaskedApiKey() + "   ›");
        if (modelValue != null) modelValue.setText(displayOr(settings.getModel(), "添加") + "   ›");
        if (connectionValue != null && !"测试中…   ›".contentEquals(connectionValue.getText())) {
            connectionValue.setText("点击测试   ›");
        }
        if (replyLanguageValue != null) replyLanguageValue.setText(settings.getReplyLanguage() + "   ›");
        if (replyLengthValue != null) replyLengthValue.setText(settings.getReplyLength() + "   ›");
        if (historyValue != null) historyValue.setText((settings.isSaveHistory() ? "开启" : "关闭") + "   ›");
    }

    private void toggleCloud() {
        if (settings.isCloudEnabled()) {
            settings.setCloudEnabled(false);
            refreshValues();
            return;
        }
        if (!settings.hasValidCloudConfig()) {
            toast("请先填写有效的 Base URL、API Key 和模型。");
            return;
        }
        new AlertDialog.Builder(this)
                .setTitle("启用云端神谕？")
                .setMessage("启用后，停笔提交的当前手写页会发送至您配置的服务以生成回信。"
                        + "ThinkPause 不会在未启用时上传内容；您可随时关闭。")
                .setNegativeButton("暂不启用", null)
                .setPositiveButton("同意并启用", (dialog, which) -> {
                    settings.setCloudConsent(true);
                    settings.setCloudEnabled(true);
                    refreshValues();
                })
                .show();
    }

    private void editBaseUrl() {
        editTextSheet("Base URL", "请输入 OpenAI 兼容服务的 HTTPS 根地址", settings.getBaseUrl(), false, value -> {
            try {
                settings.setBaseUrl(value);
                refreshValues();
            } catch (IllegalArgumentException exception) {
                toast("请输入有效的 HTTPS Base URL。\n不支持参数、片段或账户信息。");
            }
        });
    }

    private void editApiKey() {
        editTextSheet("API Key", "粘贴新 Key 以替换本机加密保存的 Key", "", true, value -> {
            if (value.trim().isEmpty()) {
                toast("未修改 API Key。");
                return;
            }
            try {
                settings.setApiKey(value);
                refreshValues();
            } catch (GeneralSecurityException | IOException exception) {
                toast("无法安全保存 API Key。请稍后重试。");
            } catch (IllegalArgumentException exception) {
                toast("API Key 格式无效，请检查后重试。");
            }
        });
    }

    private void editModel() {
        editTextSheet("模型", "例如：doubao-seed-1-6-vision", settings.getModel(), false, value -> {
            try {
                settings.setModel(value);
                refreshValues();
            } catch (IllegalArgumentException exception) {
                toast("模型 ID 只能包含字母、数字、-、_、.、: 或 /。");
            }
        });
    }

    private void confirmConnectionTest() {
        if (!settings.hasValidCloudConfig()) {
            toast("请先完成 Base URL、API Key 与模型配置。");
            return;
        }
        new AlertDialog.Builder(this)
                .setTitle("测试云端连接")
                .setMessage("将向您配置的服务发送 API Key，并请求 OpenAI 兼容的 /models 端点。"
                        + "不会上传手写内容。")
                .setNegativeButton("取消", null)
                .setPositiveButton("开始测试", (dialog, which) -> runConnectionTest())
                .show();
    }

    private void runConnectionTest() {
        connectionValue.setText("测试中…   ›");
        final String baseUrl = settings.getBaseUrl();
        final String apiKey = settings.getApiKey();
        connectionExecutor.execute(() -> {
            CloudConnectionTester.Result result = CloudConnectionTester.test(baseUrl, apiKey);
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed()) return;
                connectionValue.setText(result.userMessage() + "   ›");
                toast(result.userMessage());
            });
        });
    }

    private void chooseReplyLanguage() {
        choose("回复语言", new String[] {"简体中文", "English", "日本語"}, settings.getReplyLanguage(), settings::setReplyLanguage);
    }

    private void chooseReplyLength() {
        choose("回复长度", new String[] {"精简", "适中", "深入"}, settings.getReplyLength(), settings::setReplyLength);
    }

    private void choose(String title, String[] options, String selected, ValueConsumer save) {
        int checked = 0;
        for (int index = 0; index < options.length; index++) {
            if (options[index].equals(selected)) checked = index;
        }
        new AlertDialog.Builder(this)
                .setTitle(title)
                .setSingleChoiceItems(options, checked, (dialog, index) -> {
                    save.accept(options[index]);
                    dialog.dismiss();
                    refreshValues();
                })
                .show();
    }

    private void toggleHistory() {
        settings.setSaveHistory(!settings.isSaveHistory());
        refreshValues();
    }

    private void showPrivacyExplanation() {
        showFixedSetting("云端数据说明", "Local Only 模式下，手写内容不会离开设备。\n\n"
                + "启用云端神谕后，仅在您停笔提交时，当前手写页与必要设置会发送到您填写的 Base URL。"
                + "更换 Base URL、API Key 或模型会自动关闭云端神谕，需再次同意。\n\n"
                + "API Key 使用 Android Keystore 加密保存；界面只显示末四位，且不会写入日志。");
    }

    private void confirmClearAll() {
        new AlertDialog.Builder(this)
                .setTitle("清除所有本地数据？")
                .setMessage("此操作会删除 API Key、云端同意记录、偏好设置与本地日记，且无法撤销。")
                .setNegativeButton("取消", null)
                .setPositiveButton("清除", (dialog, which) -> clearAll())
                .show();
    }

    private void clearAll() {
        try {
            JournalRepository.open(this).clear();
            settings.clearAll();
            refreshValues();
            toast("已清除本地日记、设置与加密凭证。");
        } catch (GeneralSecurityException | IOException | JournalStorageException exception) {
            toast("无法清除安全数据，请稍后重试。");
        }
    }

    private void showFixedSetting(String title, String message) {
        new AlertDialog.Builder(this).setTitle(title).setMessage(message).setPositiveButton("知道了", null).show();
    }

    private void editTextSheet(String title, String hint, String initial, boolean secret, ValueConsumer save) {
        Dialog dialog = new Dialog(this);
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        LinearLayout sheet = new LinearLayout(this);
        sheet.setOrientation(LinearLayout.VERTICAL);
        sheet.setPadding(dp(24), dp(24), dp(24), dp(26));
        sheet.setBackground(ThinkPauseDesign.shape(Color.WHITE, dp(ThinkPauseDesign.SHEET_RADIUS_DP)));
        sheet.addView(ThinkPauseDesign.text(sheet, title, 20, ThinkPauseDesign.INK_BLACK, true));
        TextView copy = ThinkPauseDesign.text(sheet, hint, 13, Color.DKGRAY, false);
        copy.setGravity(Gravity.CENTER_VERTICAL);
        sheet.addView(copy, new LinearLayout.LayoutParams(-1, dp(52)));
        EditText input = new EditText(this);
        input.setSingleLine(true);
        input.setText(initial);
        input.setSelectAllOnFocus(!secret);
        input.setHint(secret ? "粘贴新的 API Key" : hint);
        if (secret) input.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        sheet.addView(input, new LinearLayout.LayoutParams(-1, dp(58)));
        TextView saveButton = ThinkPauseDesign.tap(sheet, "保存", 14, Color.WHITE, ThinkPauseDesign.INK_BLACK, dp(24));
        saveButton.setContentDescription("保存" + title);
        saveButton.setOnClickListener(view -> {
            save.accept(input.getText().toString());
            dialog.dismiss();
        });
        LinearLayout.LayoutParams buttonLayout = new LinearLayout.LayoutParams(-1, dp(48));
        ThinkPauseDesign.margin(buttonLayout, 0, 14, 0, 0, sheet);
        sheet.addView(saveButton, buttonLayout);
        dialog.setContentView(sheet);
        Window window = dialog.getWindow();
        if (window != null) {
            window.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
            window.setGravity(Gravity.BOTTOM);
            window.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
        }
        dialog.show();
        if (dialog.getWindow() != null) dialog.getWindow().setLayout(-1, -2);
    }

    private String shorten(String value) {
        if (value.length() <= 28) return value;
        return value.substring(0, 25) + "…";
    }

    private String displayOr(String value, String fallback) {
        return value == null || value.trim().isEmpty() ? fallback : value;
    }

    private void toast(String message) {
        Toast.makeText(this, message, Toast.LENGTH_SHORT).show();
    }

    private int dp(int value) {
        return ThinkPauseDesign.dp(getWindow().getDecorView(), value);
    }

    private interface ValueConsumer {
        void accept(String value);
    }
}
