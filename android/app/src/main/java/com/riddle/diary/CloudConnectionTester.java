package com.riddle.diary;

import java.io.IOException;
import java.net.URL;

import javax.net.ssl.HttpsURLConnection;

/** Performs a minimal OpenAI-compatible connectivity check without reading or logging response data. */
public final class CloudConnectionTester {
    private static final int CONNECT_TIMEOUT_MILLIS = 10_000;
    private static final int READ_TIMEOUT_MILLIS = 10_000;

    private CloudConnectionTester() {}

    public static Result test(String baseUrl, String apiKey) {
        if (!CloudConfigValidator.isValidBaseUrl(baseUrl) || !CloudConfigValidator.isValidKey(apiKey)) {
            return Result.invalidConfiguration();
        }
        HttpsURLConnection connection = null;
        try {
            URL url = new URL(CloudConfigValidator.modelsEndpoint(baseUrl));
            connection = (HttpsURLConnection) url.openConnection();
            connection.setRequestMethod("GET");
            connection.setInstanceFollowRedirects(false);
            connection.setConnectTimeout(CONNECT_TIMEOUT_MILLIS);
            connection.setReadTimeout(READ_TIMEOUT_MILLIS);
            connection.setRequestProperty("Accept", "application/json");
            connection.setRequestProperty("Authorization", "Bearer " + apiKey);
            int statusCode = connection.getResponseCode();
            if (statusCode >= 200 && statusCode < 300) return Result.success();
            if (statusCode == 401 || statusCode == 403) return Result.authenticationFailed();
            return Result.endpointRejected();
        } catch (IOException exception) {
            return Result.unreachable();
        } finally {
            if (connection != null) connection.disconnect();
        }
    }

    public enum Result {
        SUCCESS("连接成功"),
        INVALID_CONFIGURATION("请先完成 Base URL、API Key 与模型配置"),
        AUTHENTICATION_FAILED("已连接，但 API Key 未获授权"),
        ENDPOINT_REJECTED("服务未接受模型列表测试"),
        UNREACHABLE("无法连接到服务，请检查网络与 Base URL");

        private final String userMessage;

        Result(String userMessage) {
            this.userMessage = userMessage;
        }

        public String userMessage() {
            return userMessage;
        }

        static Result success() { return SUCCESS; }
        static Result invalidConfiguration() { return INVALID_CONFIGURATION; }
        static Result authenticationFailed() { return AUTHENTICATION_FAILED; }
        static Result endpointRejected() { return ENDPOINT_REJECTED; }
        static Result unreachable() { return UNREACHABLE; }
    }
}
