package com.riddle.diary;

import android.content.Context;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.AtomicFile;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Encrypted local history. The file lives in noBackupFilesDir so entries neither leave the app
 * sandbox nor get copied to device backups. API keys are never accepted by this repository.
 */
public final class JournalRepository {
    private static final String FILE_NAME = "thinkpause-journal-v1.bin";
    private static final String KEY_ALIAS = "thinkpause_journal_v1";
    private static final int GCM_TAG_BITS = 128;
    private static final int MAX_IV_BYTES = 32;
    private static final int MAX_PAGE_BYTES = 4 * 1024 * 1024;

    private final File directory;
    private final AtomicFile storage;

    private JournalRepository(Context context) {
        Context applicationContext = context.getApplicationContext();
        directory = applicationContext.getNoBackupFilesDir();
        storage = new AtomicFile(new File(directory, FILE_NAME));
    }

    public static JournalRepository open(Context context) {
        if (context == null) {
            throw new IllegalArgumentException("context is required");
        }
        return new JournalRepository(context);
    }

    public synchronized List<JournalEntry> list() throws JournalStorageException {
        try {
            return readEntries();
        } catch (FileNotFoundException missingFile) {
            return List.of();
        } catch (IOException | GeneralSecurityException exception) {
            throw new JournalStorageException("Could not read local journal", exception);
        }
    }

    public synchronized void save(JournalEntry entry) throws JournalStorageException {
        if (entry == null) {
            throw new IllegalArgumentException("entry is required");
        }
        try {
            List<JournalEntry> replaced = replaceEntry(readEntriesOrEmpty(), entry);
            writeEntries(replaced);
        } catch (IOException | GeneralSecurityException exception) {
            throw new JournalStorageException("Could not save local journal", exception);
        }
    }

    /** Saves a rendered handwritten page and its metadata as encrypted, no-backup local data. */
    public synchronized void saveWithPage(JournalEntry entry, byte[] pagePng)
            throws JournalStorageException {
        if (entry == null || pagePng == null || pagePng.length == 0 || pagePng.length > MAX_PAGE_BYTES) {
            throw new IllegalArgumentException("Journal page is invalid");
        }
        try {
            writeEncrypted(pageStorage(entry.getId()), pagePng);
            List<JournalEntry> replaced = replaceEntry(readEntriesOrEmpty(), entry);
            writeEntries(replaced);
        } catch (IOException | GeneralSecurityException exception) {
            // The unreferenced encrypted preview, if any, contains no plaintext and is removed on Clear All.
            throw new JournalStorageException("Could not save local journal", exception);
        }
    }

    /** Returns a decrypted PNG only to the on-device journal UI; it is never logged or uploaded. */
    public synchronized byte[] loadPage(String entryId) throws JournalStorageException {
        if (entryId == null || entryId.isBlank() || !entryId.matches("[A-Za-z0-9-]+")) {
            throw new IllegalArgumentException("entryId is invalid");
        }
        try {
            byte[] encrypted = pageStorage(entryId).readFully();
            if (encrypted.length > MAX_PAGE_BYTES + MAX_IV_BYTES + 1) {
                throw new IOException("Journal page is too large");
            }
            return decrypt(encrypted);
        } catch (FileNotFoundException missingFile) {
            return null;
        } catch (IOException | GeneralSecurityException exception) {
            throw new JournalStorageException("Could not read local journal page", exception);
        }
    }

    public synchronized boolean delete(String entryId) throws JournalStorageException {
        if (entryId == null || entryId.isBlank()) {
            throw new IllegalArgumentException("entryId is required");
        }
        try {
            List<JournalEntry> current = readEntriesOrEmpty();
            List<JournalEntry> remaining = new ArrayList<>();
            for (JournalEntry entry : current) {
                if (!entryId.equals(entry.getId())) {
                    remaining.add(entry);
                }
            }
            if (remaining.size() == current.size()) {
                return false;
            }
            writeEntries(remaining);
            pageStorage(entryId).delete();
            return true;
        } catch (IOException | GeneralSecurityException exception) {
            throw new JournalStorageException("Could not update local journal", exception);
        }
    }

    public synchronized void clear() throws JournalStorageException {
        try {
            storage.delete();
            File[] pages = directory.listFiles((folder, name) -> name.startsWith("page-") && name.endsWith(".bin"));
            if (pages != null) {
                for (File page : pages) {
                    new AtomicFile(page).delete();
                }
            }
        } catch (Exception exception) {
            throw new JournalStorageException("Could not clear local journal", exception);
        }
    }

    private List<JournalEntry> readEntriesOrEmpty() throws IOException, GeneralSecurityException {
        try {
            return readEntries();
        } catch (FileNotFoundException missingFile) {
            return List.of();
        }
    }

    private List<JournalEntry> readEntries() throws IOException, GeneralSecurityException {
        byte[] encrypted = storage.readFully();
        return JournalEntryCodec.decode(decrypt(encrypted));
    }

    private void writeEntries(List<JournalEntry> entries)
            throws IOException, GeneralSecurityException {
        writeEncrypted(storage, JournalEntryCodec.encode(entries));
    }

    private AtomicFile pageStorage(String entryId) {
        return new AtomicFile(new File(directory, "page-" + entryId + ".bin"));
    }

    private void writeEncrypted(AtomicFile target, byte[] plaintext)
            throws IOException, GeneralSecurityException {
        byte[] encrypted = encrypt(plaintext);
        FileOutputStream output = null;
        try {
            output = target.startWrite();
            output.write(encrypted);
            target.finishWrite(output);
        } catch (IOException exception) {
            if (output != null) {
                target.failWrite(output);
            }
            throw exception;
        }
    }

    private static List<JournalEntry> replaceEntry(List<JournalEntry> current, JournalEntry replacement) {
        List<JournalEntry> updated = new ArrayList<>();
        for (JournalEntry entry : current) {
            if (!replacement.getId().equals(entry.getId())) {
                updated.add(entry);
            }
        }
        updated.add(replacement);
        updated.sort(Comparator.comparingLong(JournalEntry::getCreatedAtMillis).reversed());
        if (updated.size() > JournalEntryCodec.MAX_ENTRIES) {
            updated = new ArrayList<>(updated.subList(0, JournalEntryCodec.MAX_ENTRIES));
        }
        return List.copyOf(updated);
    }

    private byte[] encrypt(byte[] plaintext) throws GeneralSecurityException, IOException {
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey());
        byte[] ciphertext = cipher.doFinal(plaintext);
        byte[] iv = cipher.getIV();
        if (iv == null || iv.length == 0 || iv.length > MAX_IV_BYTES) {
            throw new IOException("Journal encryption IV is invalid");
        }
        return ByteBuffer.allocate(1 + iv.length + ciphertext.length)
                .put((byte) iv.length)
                .put(iv)
                .put(ciphertext)
                .array();
    }

    private byte[] decrypt(byte[] packed) throws GeneralSecurityException, IOException {
        if (packed == null || packed.length < 2) {
            throw new IOException("Journal ciphertext is invalid");
        }
        ByteBuffer buffer = ByteBuffer.wrap(packed);
        int ivLength = Byte.toUnsignedInt(buffer.get());
        if (ivLength == 0 || ivLength > MAX_IV_BYTES || buffer.remaining() <= ivLength) {
            throw new IOException("Journal ciphertext is invalid");
        }
        byte[] iv = new byte[ivLength];
        buffer.get(iv);
        byte[] ciphertext = new byte[buffer.remaining()];
        buffer.get(ciphertext);
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.DECRYPT_MODE, getOrCreateKey(), new GCMParameterSpec(GCM_TAG_BITS, iv));
        return cipher.doFinal(ciphertext);
    }

    private SecretKey getOrCreateKey() throws GeneralSecurityException, IOException {
        KeyStore keyStore = KeyStore.getInstance("AndroidKeyStore");
        keyStore.load(null);
        if (keyStore.containsAlias(KEY_ALIAS)) {
            return (SecretKey) keyStore.getKey(KEY_ALIAS, null);
        }
        KeyGenerator generator = KeyGenerator.getInstance(
                KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        generator.init(new KeyGenParameterSpec.Builder(KEY_ALIAS,
                KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setKeySize(256)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build());
        return generator.generateKey();
    }
}
