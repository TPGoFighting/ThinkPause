package com.riddle.diary;

import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class CloudConfigValidatorTest {
    @Test
    public void cloudNeedsAKeyAndAModel() {
        assertFalse(CloudConfigValidator.isReady(true, "", "vision-model"));
        assertFalse(CloudConfigValidator.isReady(true, "valid-key", "   "));
        assertTrue(CloudConfigValidator.isReady(true, "valid-key", "vision-model"));
    }

    @Test
    public void localOnlyNeverStartsCloud() {
        assertFalse(CloudConfigValidator.isReady(false, "valid-key", "vision-model"));
    }

    @Test
    public void rejectsOversizedValuesBeforeTheyReachNativeCode() {
        assertFalse(CloudConfigValidator.isReady(true, repeat('k', 513), "vision-model"));
        assertFalse(CloudConfigValidator.isReady(true, "valid-key", repeat('m', 129)));
    }

    @Test
    public void acceptsOnlySecureAbsoluteBaseUrlsAndNormalizesTrailingSlash() {
        assertTrue(CloudConfigValidator.isValidBaseUrl("https://api.example.com/v1"));
        assertFalse(CloudConfigValidator.isValidBaseUrl("http://api.example.com/v1"));
        assertFalse(CloudConfigValidator.isValidBaseUrl("https://"));
        assertFalse(CloudConfigValidator.isValidBaseUrl("https://user@example.com/v1"));
        assertFalse(CloudConfigValidator.isValidBaseUrl("https://api.example.com/v1#fragment"));
        assertFalse(CloudConfigValidator.isValidBaseUrl("https://api.example.com/v1?debug=true"));
        org.junit.Assert.assertEquals(
                "https://api.example.com/v1",
                CloudConfigValidator.normalizeBaseUrl("https://api.example.com/v1/"));
    }

    @Test
    public void rejectsMalformedKeysAndModelIds() {
        assertFalse(CloudConfigValidator.isValidKey("short"));
        assertFalse(CloudConfigValidator.isValidKey("key with spaces"));
        assertFalse(CloudConfigValidator.isValidKey("valid-key\n"));
        assertTrue(CloudConfigValidator.isValidKey("sk-test_12345678"));
        assertFalse(CloudConfigValidator.isValidModel("model with spaces"));
        assertFalse(CloudConfigValidator.isValidModel("../../model"));
        assertTrue(CloudConfigValidator.isValidModel("doubao-seed-1-6-vision"));
    }

    @Test
    public void buildsTheOpenAiCompatibleModelsEndpoint() {
        org.junit.Assert.assertEquals(
                "https://api.example.com/v1/models",
                CloudConfigValidator.modelsEndpoint("https://api.example.com/v1/"));
    }

    private static String repeat(char value, int count) {
        StringBuilder result = new StringBuilder(count);
        for (int i = 0; i < count; i++) {
            result.append(value);
        }
        return result.toString();
    }
}
