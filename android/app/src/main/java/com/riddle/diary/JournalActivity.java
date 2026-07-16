package com.riddle.diary;

import android.app.Activity;
import android.app.AlertDialog;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.GridLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Calendar;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;

/** Local-only journal browser. Entries are read from JournalRepository, never from cloud settings. */
public final class JournalActivity extends Activity {
    private static final Locale CHINESE = Locale.SIMPLIFIED_CHINESE;

    private final Calendar displayedMonth = Calendar.getInstance(CHINESE);
    private JournalRepository repository;
    private LinearLayout page;
    private List<JournalEntry> entries = List.of();
    private String query = "";
    private int selectedDay = -1;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        displayedMonth.set(Calendar.DAY_OF_MONTH, 1);
        repository = JournalRepository.open(this);
        buildPage();
        reloadEntries();
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (page != null) {
            reloadEntries();
        }
    }

    private void buildPage() {
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(ThinkPauseDesign.WARM_PAPER);
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        page = new LinearLayout(this);
        page.setOrientation(LinearLayout.VERTICAL);
        page.setPadding(dp(16), dp(18), dp(16), dp(96));
        scroll.addView(page, new ScrollView.LayoutParams(-1, -2));
        root.addView(scroll, new FrameLayout.LayoutParams(-1, -1));

        TextView add = ThinkPauseDesign.tap(root, "+", 28, ThinkPauseDesign.ORACLE_BROWN,
                ThinkPauseDesign.ACCENT_SAND, dp(28));
        add.setContentDescription("新建手写页");
        add.setOnClickListener(view -> finish());
        FrameLayout.LayoutParams addParams = new FrameLayout.LayoutParams(dp(56), dp(56),
                Gravity.END | Gravity.BOTTOM);
        addParams.setMargins(0, 0, dp(22), dp(22));
        root.addView(add, addParams);
        setContentView(root);
    }

    private void reloadEntries() {
        try {
            entries = repository.list();
            render();
        } catch (JournalStorageException exception) {
            entries = List.of();
            renderStorageError();
        }
    }

    private void renderStorageError() {
        page.removeAllViews();
        addHeader();
        TextView error = ThinkPauseDesign.text(page,
                "暂时无法读取本地日记\n你的内容没有被上传或删除。请稍后重试。",
                15, ThinkPauseDesign.INK_BLACK, false);
        error.setGravity(Gravity.CENTER);
        error.setPadding(dp(24), dp(42), dp(24), dp(42));
        error.setBackground(ThinkPauseDesign.shape(Color.WHITE, dp(ThinkPauseDesign.CARD_RADIUS_DP)));
        page.addView(error, fullWidthParams(dp(18)));
    }

    private void render() {
        page.removeAllViews();
        addHeader();
        addMonthHeader();
        addCalendar();
        addListHeader();
        addJournalCards(filterEntries());
    }

    private void addHeader() {
        LinearLayout header = new LinearLayout(this);
        header.setGravity(Gravity.CENTER_VERTICAL);

        TextView back = ThinkPauseDesign.text(header, "‹", 34, ThinkPauseDesign.INK_BLACK, false);
        back.setGravity(Gravity.CENTER);
        back.setContentDescription("返回书写页");
        back.setClickable(true);
        back.setFocusable(true);
        back.setOnClickListener(view -> finish());
        header.addView(back, new LinearLayout.LayoutParams(dp(48), dp(52)));

        TextView title = ThinkPauseDesign.text(header, "日记", 18, ThinkPauseDesign.INK_BLACK, true);
        title.setGravity(Gravity.CENTER);
        header.addView(title, new LinearLayout.LayoutParams(0, dp(52), 1));

        TextView search = ThinkPauseDesign.text(header, "⌕", 28, ThinkPauseDesign.INK_BLACK, false);
        search.setGravity(Gravity.CENTER);
        search.setContentDescription("搜索本地日记");
        search.setClickable(true);
        search.setFocusable(true);
        search.setOnClickListener(view -> showSearchDialog());
        header.addView(search, new LinearLayout.LayoutParams(dp(48), dp(52)));
        page.addView(header);
    }

    private void addMonthHeader() {
        LinearLayout header = new LinearLayout(this);
        header.setGravity(Gravity.CENTER_VERTICAL);
        TextView previous = navButton(header, "‹", "上个月", view -> moveMonth(-1));
        header.addView(previous, new LinearLayout.LayoutParams(dp(48), dp(48)));
        TextView month = ThinkPauseDesign.text(header, monthLabel(), 16, ThinkPauseDesign.INK_BLACK, true);
        month.setGravity(Gravity.CENTER);
        header.addView(month, new LinearLayout.LayoutParams(0, dp(48), 1));
        TextView next = navButton(header, "›", "下个月", view -> moveMonth(1));
        header.addView(next, new LinearLayout.LayoutParams(dp(48), dp(48)));
        page.addView(header);
    }

    private TextView navButton(View parent, String text, String description, View.OnClickListener listener) {
        TextView button = ThinkPauseDesign.text(parent, text, 30, ThinkPauseDesign.INK_BLACK, false);
        button.setGravity(Gravity.CENTER);
        button.setContentDescription(description);
        button.setClickable(true);
        button.setFocusable(true);
        button.setOnClickListener(listener);
        return button;
    }

    private void addCalendar() {
        LinearLayout calendar = new LinearLayout(this);
        calendar.setOrientation(LinearLayout.VERTICAL);
        calendar.setPadding(dp(8), dp(6), dp(8), dp(8));
        calendar.setBackground(ThinkPauseDesign.shape(Color.WHITE, dp(ThinkPauseDesign.CARD_RADIUS_DP)));

        LinearLayout weekdays = new LinearLayout(this);
        String[] labels = {"日", "一", "二", "三", "四", "五", "六"};
        for (String label : labels) {
            TextView weekday = ThinkPauseDesign.text(weekdays, label, 11, ThinkPauseDesign.ORACLE_BROWN, true);
            weekday.setGravity(Gravity.CENTER);
            weekdays.addView(weekday, new LinearLayout.LayoutParams(0, dp(28), 1));
        }
        calendar.addView(weekdays);

        GridLayout days = new GridLayout(this);
        days.setColumnCount(7);
        Calendar cursor = (Calendar) displayedMonth.clone();
        int start = cursor.get(Calendar.DAY_OF_WEEK) - Calendar.SUNDAY;
        int totalDays = cursor.getActualMaximum(Calendar.DAY_OF_MONTH);
        for (int index = 0; index < start; index++) {
            addCalendarCell(days, "", false, -1);
        }
        for (int day = 1; day <= totalDays; day++) {
            addCalendarCell(days, String.valueOf(day), hasEntryOnDay(day), day);
        }
        calendar.addView(days, new LinearLayout.LayoutParams(-1, -2));
        page.addView(calendar, fullWidthParams(dp(14)));
    }

    private void addCalendarCell(GridLayout grid, String text, boolean hasEntry, int day) {
        TextView cell = ThinkPauseDesign.text(grid, hasEntry ? text + "\n•" : text, 12,
                hasEntry ? ThinkPauseDesign.ORACLE_BROWN : ThinkPauseDesign.INK_BLACK, hasEntry);
        cell.setGravity(Gravity.CENTER);
        cell.setMinHeight(dp(48));
        if (day > 0) {
            boolean isSelected = selectedDay == day;
            cell.setBackground(ThinkPauseDesign.shape(isSelected ? ThinkPauseDesign.ACCENT_SAND : Color.TRANSPARENT,
                    dp(16)));
            cell.setContentDescription((hasEntry ? "有日记，" : "查看 ") + monthLabel() + day + "日");
            cell.setClickable(true);
            cell.setFocusable(true);
            cell.setOnClickListener(view -> {
                selectedDay = day;
                render();
            });
        }
        GridLayout.LayoutParams params = new GridLayout.LayoutParams(
                GridLayout.spec(GridLayout.UNDEFINED, 1f), GridLayout.spec(GridLayout.UNDEFINED, 1f));
        params.width = 0;
        params.height = dp(48);
        grid.addView(cell, params);
    }

    private void addListHeader() {
        LinearLayout header = new LinearLayout(this);
        header.setGravity(Gravity.CENTER_VERTICAL);
        String filter = selectedDay > 0 ? displayedMonth.get(Calendar.MONTH) + 1 + "月" + selectedDay + "日" : "本月全部";
        String suffix = query.isBlank() ? "" : " · 搜索中";
        TextView title = ThinkPauseDesign.text(header, filter + suffix, 14, ThinkPauseDesign.INK_BLACK, true);
        header.addView(title, new LinearLayout.LayoutParams(0, dp(44), 1));
        if (selectedDay > 0 || !query.isBlank()) {
            TextView reset = ThinkPauseDesign.text(header, "清除筛选", 13, ThinkPauseDesign.ORACLE_BROWN, true);
            reset.setGravity(Gravity.CENTER);
            reset.setContentDescription("清除日记筛选");
            reset.setClickable(true);
            reset.setFocusable(true);
            reset.setOnClickListener(view -> {
                selectedDay = -1;
                query = "";
                render();
            });
            header.addView(reset, new LinearLayout.LayoutParams(dp(86), dp(44)));
        }
        page.addView(header);
    }

    private void addJournalCards(List<JournalEntry> filtered) {
        if (filtered.isEmpty()) {
            addEmptyState();
            return;
        }
        if (!ThinkPauseDesign.isTablet(this)) {
            for (JournalEntry entry : filtered) {
                page.addView(createCard(entry), fullWidthParams(dp(10)));
            }
            return;
        }
        for (int index = 0; index < filtered.size(); index += 2) {
            LinearLayout row = new LinearLayout(this);
            row.setGravity(Gravity.TOP);
            row.addView(createCard(filtered.get(index)), weightedCardParams(false));
            if (index + 1 < filtered.size()) {
                row.addView(createCard(filtered.get(index + 1)), weightedCardParams(true));
            } else {
                row.addView(new View(this), weightedCardParams(true));
            }
            page.addView(row, fullWidthParams(dp(12)));
        }
    }

    private void addEmptyState() {
        TextView empty = ThinkPauseDesign.text(page,
                "这里还没有保存的手写页\n完成书写后，选择“保存到日记”即可只在本机留存。",
                15, ThinkPauseDesign.INK_BLACK, false);
        empty.setGravity(Gravity.CENTER);
        empty.setLineSpacing(dp(5), 1f);
        empty.setPadding(dp(24), dp(42), dp(24), dp(42));
        empty.setBackground(ThinkPauseDesign.shape(Color.WHITE, dp(ThinkPauseDesign.CARD_RADIUS_DP)));
        page.addView(empty, fullWidthParams(dp(12)));
    }

    private LinearLayout createCard(JournalEntry entry) {
        LinearLayout card = new LinearLayout(this);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setPadding(dp(14), dp(14), dp(12), dp(12));
        card.setBackground(ThinkPauseDesign.shape(Color.WHITE, dp(ThinkPauseDesign.CARD_RADIUS_DP)));

        Bitmap pagePreview = loadPagePreview(entry);
        if (pagePreview != null) {
            ImageView preview = new ImageView(this);
            preview.setImageBitmap(pagePreview);
            // A page is portrait while a journal card is wide; fit it to the card so ink near
            // the top or bottom is never silently cropped out of the local preview.
            preview.setScaleType(ImageView.ScaleType.FIT_XY);
            preview.setContentDescription("已加密保存的手写页预览");
            preview.setBackground(ThinkPauseDesign.shape(0xFFFDFBF6, dp(10)));
            card.addView(preview, new LinearLayout.LayoutParams(-1, dp(112)));
        } else {
            TextView preview = ThinkPauseDesign.text(card, previewFor(entry), 15, ThinkPauseDesign.INK_BLACK, false);
            preview.setGravity(Gravity.TOP | Gravity.START);
            preview.setMaxLines(4);
            preview.setLineSpacing(dp(3), 1f);
            preview.setBackground(ThinkPauseDesign.shape(0xFFFDFBF6, dp(10)));
            preview.setPadding(dp(12), dp(12), dp(12), dp(12));
            card.addView(preview, new LinearLayout.LayoutParams(-1, dp(112)));
        }

        LinearLayout metadata = new LinearLayout(this);
        metadata.setGravity(Gravity.CENTER_VERTICAL);
        TextView date = ThinkPauseDesign.text(metadata, formatDate(entry), 13, ThinkPauseDesign.INK_BLACK, true);
        metadata.addView(date, new LinearLayout.LayoutParams(0, dp(32), 1));
        TextView delete = ThinkPauseDesign.text(metadata, "删除", 12, ThinkPauseDesign.ORACLE_BROWN, true);
        delete.setGravity(Gravity.CENTER);
        delete.setContentDescription("删除这条日记");
        delete.setClickable(true);
        delete.setFocusable(true);
        delete.setOnClickListener(view -> confirmDelete(entry));
        metadata.addView(delete, new LinearLayout.LayoutParams(dp(52), dp(32)));
        card.addView(metadata, new LinearLayout.LayoutParams(-1, dp(34)));

        String state = entry.hasOracleReply() ? "✦ 已保存神谕回复" : "○ 仅本地手写";
        TextView replyState = ThinkPauseDesign.text(card, state, 11,
                entry.hasOracleReply() ? ThinkPauseDesign.ORACLE_BROWN : Color.DKGRAY, false);
        card.addView(replyState, new LinearLayout.LayoutParams(-1, dp(24)));
        return card;
    }

    private Bitmap loadPagePreview(JournalEntry entry) {
        try {
            byte[] png = repository.loadPage(entry.getId());
            return png == null ? null : BitmapFactory.decodeByteArray(png, 0, png.length);
        } catch (JournalStorageException exception) {
            // Preserve a usable metadata card when only its preview cannot be read.
            return null;
        }
    }

    private List<JournalEntry> filterEntries() {
        List<JournalEntry> filtered = new ArrayList<>();
        for (JournalEntry entry : entries) {
            Calendar created = Calendar.getInstance(CHINESE);
            created.setTimeInMillis(entry.getCreatedAtMillis());
            if (created.get(Calendar.YEAR) != displayedMonth.get(Calendar.YEAR)
                    || created.get(Calendar.MONTH) != displayedMonth.get(Calendar.MONTH)) {
                continue;
            }
            if (selectedDay > 0 && created.get(Calendar.DAY_OF_MONTH) != selectedDay) {
                continue;
            }
            if (!query.isBlank() && !containsQuery(entry, query)) {
                continue;
            }
            filtered.add(entry);
        }
        filtered.sort(Comparator.comparingLong(JournalEntry::getCreatedAtMillis).reversed());
        return List.copyOf(filtered);
    }

    private boolean hasEntryOnDay(int day) {
        for (JournalEntry entry : entries) {
            Calendar created = Calendar.getInstance(CHINESE);
            created.setTimeInMillis(entry.getCreatedAtMillis());
            if (created.get(Calendar.YEAR) == displayedMonth.get(Calendar.YEAR)
                    && created.get(Calendar.MONTH) == displayedMonth.get(Calendar.MONTH)
                    && created.get(Calendar.DAY_OF_MONTH) == day) {
                return true;
            }
        }
        return false;
    }

    private static boolean containsQuery(JournalEntry entry, String value) {
        String normalized = value.trim().toLowerCase(CHINESE);
        return entry.getPreview().toLowerCase(CHINESE).contains(normalized)
                || entry.getOracleReply().toLowerCase(CHINESE).contains(normalized);
    }

    private void moveMonth(int offset) {
        displayedMonth.add(Calendar.MONTH, offset);
        selectedDay = -1;
        render();
    }

    private void showSearchDialog() {
        EditText input = new EditText(this);
        input.setSingleLine(true);
        input.setHint("搜索手写内容或神谕回复");
        input.setText(query);
        input.setSelectAllOnFocus(false);
        new AlertDialog.Builder(this)
                .setTitle("搜索本地日记")
                .setView(input)
                .setNegativeButton("取消", null)
                .setPositiveButton("应用", (dialog, which) -> {
                    query = input.getText().toString().trim();
                    render();
                })
                .show();
    }

    private void confirmDelete(JournalEntry entry) {
        new AlertDialog.Builder(this)
                .setTitle("删除这条日记？")
                .setMessage("删除后无法恢复，内容只会从此设备移除。")
                .setNegativeButton("取消", null)
                .setPositiveButton("删除", (dialog, which) -> deleteEntry(entry))
                .show();
    }

    private void deleteEntry(JournalEntry entry) {
        try {
            repository.delete(entry.getId());
            reloadEntries();
        } catch (JournalStorageException exception) {
            Toast.makeText(this, "无法删除本地日记，请稍后重试。", Toast.LENGTH_SHORT).show();
        }
    }

    private String monthLabel() {
        return new SimpleDateFormat("yyyy年M月", CHINESE).format(displayedMonth.getTime());
    }

    private String formatDate(JournalEntry entry) {
        return new SimpleDateFormat("M月d日 HH:mm", CHINESE).format(entry.getCreatedAtMillis());
    }

    private static String previewFor(JournalEntry entry) {
        return entry.getPreview().isBlank() ? "一页未命名手写" : entry.getPreview();
    }

    private LinearLayout.LayoutParams fullWidthParams(int bottomMargin) {
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(-1, -2);
        params.setMargins(0, 0, 0, dp(bottomMargin));
        return params;
    }

    private LinearLayout.LayoutParams weightedCardParams(boolean secondColumn) {
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(0, -2, 1f);
        params.setMargins(secondColumn ? dp(6) : 0, 0, secondColumn ? 0 : dp(6), 0);
        return params;
    }

    private int dp(int value) {
        return ThinkPauseDesign.dp(getWindow().getDecorView(), value);
    }
}
