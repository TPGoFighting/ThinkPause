package com.riddle.diary;

import java.util.Objects;
import java.util.UUID;

/** Immutable, local-only summary of one saved ThinkPause page. */
public final class JournalEntry {
    public static final int MAX_ID_LENGTH = 128;
    public static final int MAX_PREVIEW_LENGTH = 1600;
    public static final int MAX_REPLY_LENGTH = 2400;

    private final String id;
    private final long createdAtMillis;
    private final String preview;
    private final String oracleReply;

    public JournalEntry(String id, long createdAtMillis, String preview, String oracleReply) {
        this.id = requireId(id);
        if (createdAtMillis <= 0L) {
            throw new IllegalArgumentException("createdAtMillis must be positive");
        }
        this.createdAtMillis = createdAtMillis;
        this.preview = requireBounded("preview", preview, MAX_PREVIEW_LENGTH);
        this.oracleReply = requireBounded("oracleReply", oracleReply, MAX_REPLY_LENGTH);
    }

    public static JournalEntry createNow(String preview, String oracleReply) {
        return new JournalEntry(UUID.randomUUID().toString(), System.currentTimeMillis(), preview, oracleReply);
    }

    public String getId() {
        return id;
    }

    public long getCreatedAtMillis() {
        return createdAtMillis;
    }

    public String getPreview() {
        return preview;
    }

    public String getOracleReply() {
        return oracleReply;
    }

    public boolean hasOracleReply() {
        return !oracleReply.isBlank();
    }

    private static String requireId(String value) {
        if (value == null || value.isBlank() || value.length() > MAX_ID_LENGTH
                || !value.matches("[A-Za-z0-9-]+")) {
            throw new IllegalArgumentException("id must be non-empty and bounded");
        }
        return value;
    }

    private static String requireBounded(String field, String value, int maximumLength) {
        if (value == null || value.length() > maximumLength) {
            throw new IllegalArgumentException(field + " must be non-null and bounded");
        }
        return value;
    }

    @Override
    public boolean equals(Object other) {
        if (this == other) {
            return true;
        }
        if (!(other instanceof JournalEntry)) {
            return false;
        }
        JournalEntry entry = (JournalEntry) other;
        return createdAtMillis == entry.createdAtMillis
                && id.equals(entry.id)
                && preview.equals(entry.preview)
                && oracleReply.equals(entry.oracleReply);
    }

    @Override
    public int hashCode() {
        return Objects.hash(id, createdAtMillis, preview, oracleReply);
    }
}
