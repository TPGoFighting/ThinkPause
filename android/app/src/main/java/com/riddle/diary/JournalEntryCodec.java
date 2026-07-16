package com.riddle.diary;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.EOFException;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

/** Versioned binary codec kept independent from Android APIs so it can be unit tested on the JVM. */
public final class JournalEntryCodec {
    private static final int MAGIC = 0x54504A31; // TPJ1
    private static final int VERSION = 1;
    static final int MAX_ENTRIES = 100;

    private JournalEntryCodec() {}

    public static byte[] encode(List<JournalEntry> entries) throws IOException {
        if (entries == null || entries.size() > MAX_ENTRIES) {
            throw new IllegalArgumentException("Journal entry count is invalid");
        }
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        try (DataOutputStream output = new DataOutputStream(bytes)) {
            output.writeInt(MAGIC);
            output.writeInt(VERSION);
            output.writeInt(entries.size());
            for (JournalEntry entry : entries) {
                output.writeUTF(entry.getId());
                output.writeLong(entry.getCreatedAtMillis());
                output.writeUTF(entry.getPreview());
                output.writeUTF(entry.getOracleReply());
            }
        }
        return bytes.toByteArray();
    }

    public static List<JournalEntry> decode(byte[] bytes) throws IOException {
        if (bytes == null) {
            throw new IOException("Journal payload is missing");
        }
        try (DataInputStream input = new DataInputStream(new ByteArrayInputStream(bytes))) {
            if (input.readInt() != MAGIC || input.readInt() != VERSION) {
                throw new IOException("Journal payload version is not supported");
            }
            int count = input.readInt();
            if (count < 0 || count > MAX_ENTRIES) {
                throw new IOException("Journal entry count is invalid");
            }
            List<JournalEntry> entries = new ArrayList<>(count);
            for (int index = 0; index < count; index++) {
                entries.add(new JournalEntry(
                        input.readUTF(), input.readLong(), input.readUTF(), input.readUTF()));
            }
            if (input.available() != 0) {
                throw new IOException("Journal payload has unexpected trailing data");
            }
            return List.copyOf(entries);
        } catch (EOFException | IllegalArgumentException exception) {
            throw new IOException("Journal payload is malformed", exception);
        }
    }
}
