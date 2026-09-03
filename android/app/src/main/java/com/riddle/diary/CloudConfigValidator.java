package com.riddle.diary;

import java.net.URI;
import java.net.URISyntaxException;
import java.util.Locale;

/** Validates and normalizes configuration before it can reach the cloud client or native core. */
public final class CloudConfigValidator {
    static final int MAX_KEY_LENGTH = 512;
    static final int MAX_MODEL_LENGTH = 128;
    static final int MAX_BASE_URL_LENGTH = 256;
    private static final int MIN_KEY_LENGTH = 8;

    private CloudConfigValidator() {}

    public static boolean isReady(boolean cloudEnabled, String apiKey, String model) {
        return cloudEnabled && isValidKey(apiKey) && isValidModel(model);
    }

    public static boolean isValidKey(String value) {
        if (!hasText(value)) return false;
        if (value.length() < MIN_KEY_LENGTH || value.length() > MAX_KEY_LENGTH) return false;
        for (int index = 0; index < value.length(); index++) {
            char character = value.charAt(index);
            if (Character.isWhitespace(character) || Character.isISOControl(character)) return false;
        }
        return true;
    }

    public static boolean isValidModel(String value) {
        if (!hasText(value)) return false;
        String model = value.trim();
        if (model.length() > MAX_MODEL_LENGTH || model.startsWith(".") || model.contains("..")) return false;
        for (int index = 0; index < model.length(); index++) {
            char character = model.charAt(index);
            boolean allowed = Character.isLetterOrDigit(character)
                    || character == '-' || character == '_' || character == '.' || character == ':' || character == '/';
            if (!allowed) return false;
        }
        return true;
    }

    public static boolean isValidBaseUrl(String value) {
        if (!hasText(value) || value.trim().length() > MAX_BASE_URL_LENGTH) return false;
        try {
            URI uri = new URI(value.trim());
            return "https".equalsIgnoreCase(uri.getScheme())
                    && hasText(uri.getHost())
                    && uri.getUserInfo() == null
                    && uri.getRawQuery() == null
                    && uri.getRawFragment() == null;
        } catch (URISyntaxException exception) {
            return false;
        }
    }

    public static String normalizeBaseUrl(String value) {
        if (!isValidBaseUrl(value)) throw new IllegalArgumentException("Invalid HTTPS base URL");
        String normalized = value.trim();
        while (normalized.endsWith("/")) {
            normalized = normalized.substring(0, normalized.length() - 1);
        }
        return normalized.toLowerCase(Locale.ROOT).startsWith("https://")
                ? "https://" + normalized.substring("https://".length())
                : normalized;
    }

    public static String modelsEndpoint(String baseUrl) {
        return normalizeBaseUrl(baseUrl) + "/models";
    }

    private static boolean hasText(String value) {
        return value != null && !value.trim().isEmpty();
    }
}
