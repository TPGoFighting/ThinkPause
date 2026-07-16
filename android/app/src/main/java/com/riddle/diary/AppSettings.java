package com.riddle.diary;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.KeyStore;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/** Stores local preferences and encrypts the API key with an Android Keystore AES-GCM key. */
public final class AppSettings {
    private static final String PREFS = "thinkpause_settings";
    private static final String KEY_ALIAS = "thinkpause_api_key_v1";
    private static final String KEY_API_KEY = "encrypted_api_key";
    private static final String KEY_CLOUD_ENABLED = "cloud_enabled";
    private static final String KEY_CLOUD_CONSENT = "cloud_consent";
    private static final String KEY_MODEL = "model";
    private static final String KEY_BASE_URL = "base_url";
    private static final String KEY_REPLY_LANGUAGE = "reply_language";
    private static final String KEY_REPLY_LENGTH = "reply_length";
    private static final String KEY_SAVE_HISTORY = "save_history";
    private static final String KEY_PRIVACY_SEEN = "privacy_seen";
    private static final String DEFAULT_BASE_URL = "https://ark.cn-beijing.volces.com/api/v3";
    private static final String DEFAULT_REPLY_LANGUAGE = "简体中文";
    private static final String DEFAULT_REPLY_LENGTH = "适中";

    private final SharedPreferences preferences;

    public AppSettings(Context context) {
        preferences = context.getApplicationContext().getSharedPreferences(PREFS, Context.MODE_PRIVATE);
    }

    public boolean isCloudEnabled() {
        return preferences.getBoolean(KEY_CLOUD_ENABLED, false);
    }

    public boolean hasCloudConsent() {
        return preferences.getBoolean(KEY_CLOUD_CONSENT, false);
    }

    /** Enabling is only possible after valid configuration and explicit consent. */
    public void setCloudEnabled(boolean enabled) {
        if (enabled && (!hasValidCloudConfig() || !hasCloudConsent())) {
            throw new IllegalStateException("Cloud configuration or consent is missing");
        }
        preferences.edit().putBoolean(KEY_CLOUD_ENABLED, enabled).apply();
    }

    public void setCloudConsent(boolean granted) {
        SharedPreferences.Editor editor = preferences.edit().putBoolean(KEY_CLOUD_CONSENT, granted);
        if (!granted) editor.putBoolean(KEY_CLOUD_ENABLED, false);
        editor.apply();
    }

    public String getModel() {
        return preferences.getString(KEY_MODEL, "");
    }

    public void setModel(String model) {
        if (!CloudConfigValidator.isValidModel(model)) throw new IllegalArgumentException("Invalid model ID");
        invalidateCloudConsent(preferences.edit().putString(KEY_MODEL, model.trim())).apply();
    }

    public String getBaseUrl() {
        return preferences.getString(KEY_BASE_URL, DEFAULT_BASE_URL);
    }

    public void setBaseUrl(String baseUrl) {
        String normalized = CloudConfigValidator.normalizeBaseUrl(baseUrl);
        invalidateCloudConsent(preferences.edit().putString(KEY_BASE_URL, normalized)).apply();
    }

    public boolean hasApiKey() {
        return CloudConfigValidator.isValidKey(getApiKey());
    }

    /** Returns the key only to the in-process cloud bridge. Never log or display this value. */
    public String getApiKey() {
        String packed = preferences.getString(KEY_API_KEY, "");
        if (packed == null || packed.isEmpty()) return "";
        try {
            String[] parts = packed.split("\\.", 2);
            if (parts.length != 2) return "";
            byte[] iv = Base64.decode(parts[0], Base64.URL_SAFE | Base64.NO_WRAP);
            byte[] ciphertext = Base64.decode(parts[1], Base64.URL_SAFE | Base64.NO_WRAP);
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, getOrCreateKey(), new GCMParameterSpec(128, iv));
            return new String(cipher.doFinal(ciphertext), StandardCharsets.UTF_8);
        } catch (GeneralSecurityException | IOException | IllegalArgumentException ignored) {
            return "";
        }
    }

    public String getMaskedApiKey() {
        String apiKey = getApiKey();
        if (!CloudConfigValidator.isValidKey(apiKey)) return "添加";
        int visibleStart = Math.max(0, apiKey.length() - 4);
        return "已保存 ···· " + apiKey.substring(visibleStart);
    }

    public void setApiKey(String apiKey) throws GeneralSecurityException, IOException {
        if (apiKey == null || apiKey.trim().isEmpty()) {
            invalidateCloudConsent(preferences.edit().remove(KEY_API_KEY)).apply();
            return;
        }
        String key = apiKey;
        if (!CloudConfigValidator.isValidKey(key)) throw new IllegalArgumentException("Invalid API key");
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey());
        byte[] ciphertext = cipher.doFinal(key.getBytes(StandardCharsets.UTF_8));
        String packed = Base64.encodeToString(cipher.getIV(), Base64.URL_SAFE | Base64.NO_WRAP)
                + "." + Base64.encodeToString(ciphertext, Base64.URL_SAFE | Base64.NO_WRAP);
        invalidateCloudConsent(preferences.edit().putString(KEY_API_KEY, packed)).apply();
    }

    public boolean hasValidCloudConfig() {
        return CloudConfigValidator.isValidBaseUrl(getBaseUrl())
                && CloudConfigValidator.isValidKey(getApiKey())
                && CloudConfigValidator.isValidModel(getModel());
    }

    public boolean isCloudReady() {
        return isCloudEnabled() && hasCloudConsent() && hasValidCloudConfig();
    }

    public String getReplyLanguage() {
        return preferences.getString(KEY_REPLY_LANGUAGE, DEFAULT_REPLY_LANGUAGE);
    }

    public void setReplyLanguage(String language) {
        if (language == null || language.trim().isEmpty()) throw new IllegalArgumentException("Reply language is required");
        preferences.edit().putString(KEY_REPLY_LANGUAGE, language.trim()).apply();
    }

    public String getReplyLength() {
        return preferences.getString(KEY_REPLY_LENGTH, DEFAULT_REPLY_LENGTH);
    }

    public void setReplyLength(String length) {
        if (length == null || length.trim().isEmpty()) throw new IllegalArgumentException("Reply length is required");
        preferences.edit().putString(KEY_REPLY_LENGTH, length.trim()).apply();
    }

    public boolean isSaveHistory() {
        return preferences.getBoolean(KEY_SAVE_HISTORY, true);
    }

    public void setSaveHistory(boolean enabled) {
        preferences.edit().putBoolean(KEY_SAVE_HISTORY, enabled).apply();
    }

    public boolean hasSeenPrivacyNotice() {
        return preferences.getBoolean(KEY_PRIVACY_SEEN, false);
    }

    public void setPrivacyNoticeSeen() {
        preferences.edit().putBoolean(KEY_PRIVACY_SEEN, true).apply();
    }

    public void clearAll() throws GeneralSecurityException, IOException {
        KeyStore store = KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        if (store.containsAlias(KEY_ALIAS)) store.deleteEntry(KEY_ALIAS);
        preferences.edit().clear().apply();
    }

    private SharedPreferences.Editor invalidateCloudConsent(SharedPreferences.Editor editor) {
        return editor.putBoolean(KEY_CLOUD_CONSENT, false).putBoolean(KEY_CLOUD_ENABLED, false);
    }

    private SecretKey getOrCreateKey() throws GeneralSecurityException, IOException {
        KeyStore store = KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        if (store.containsAlias(KEY_ALIAS)) return (SecretKey) store.getKey(KEY_ALIAS, null);
        KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        generator.init(new KeyGenParameterSpec.Builder(KEY_ALIAS,
                KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setKeySize(256)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build());
        return generator.generateKey();
    }
}
