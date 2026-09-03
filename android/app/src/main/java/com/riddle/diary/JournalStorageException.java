package com.riddle.diary;

/** A safe error boundary for encrypted local history storage. */
public final class JournalStorageException extends Exception {
    public JournalStorageException(String message, Throwable cause) {
        super(message, cause);
    }
}
