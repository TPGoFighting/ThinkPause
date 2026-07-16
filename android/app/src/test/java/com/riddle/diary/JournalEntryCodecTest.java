package com.riddle.diary;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import java.io.IOException;
import java.util.List;

import org.junit.Test;

public class JournalEntryCodecTest {
    @Test
    public void roundTripsChineseEntryWithoutLosingSensitiveText() throws IOException {
        JournalEntry original = new JournalEntry(
                "entry-1", 1_721_000_000_000L, "今天想慢一点。", "你已经在前进了。");

        List<JournalEntry> decoded = JournalEntryCodec.decode(JournalEntryCodec.encode(List.of(original)));

        assertEquals(List.of(original), decoded);
    }

    @Test
    public void rejectsMalformedPayloadInsteadOfReturningPartialHistory() {
        try {
            JournalEntryCodec.decode(new byte[] {1, 2, 3});
        } catch (IOException expected) {
            return;
        }
        throw new AssertionError("Malformed journal data must be rejected");
    }

    @Test
    public void entryExposesOracleReplyStateAndValidatesBoundedContent() {
        JournalEntry localOnly = new JournalEntry("entry-2", 1L, "只留给自己", "");

        assertFalse(localOnly.hasOracleReply());
        assertTrue(new JournalEntry("entry-3", 2L, "记录", "回应").hasOracleReply());
    }

    @Test(expected = IllegalArgumentException.class)
    public void rejectsOversizedPreviewAtTheStorageBoundary() {
        new JournalEntry("entry-4", 1L, repeat('字', 1601), "");
    }

    private static String repeat(char value, int count) {
        StringBuilder result = new StringBuilder(count);
        for (int index = 0; index < count; index++) {
            result.append(value);
        }
        return result.toString();
    }
}
