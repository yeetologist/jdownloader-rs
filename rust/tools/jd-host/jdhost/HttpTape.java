package jdhost;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Base64;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;

public final class HttpTape {
    public static final int VERSION = 1;

    private static final ThreadLocal<HttpTape> CURRENT = new ThreadLocal<>();

    public static HttpTape current() {
        return CURRENT.get();
    }

    public static void setCurrent(HttpTape tape) {
        if (tape == null) {
            CURRENT.remove();
        } else {
            CURRENT.set(tape);
        }
    }

    public static final class Step {
        public final String method;
        public final String url;
        public final List<String[]> requestHeaders;
        public final byte[] requestBody;
        public final int status;
        public final List<String[]> responseHeaders;
        public byte[] responseBody;

        public Step(
            String method,
            String url,
            List<String[]> requestHeaders,
            byte[] requestBody,
            int status,
            List<String[]> responseHeaders,
            byte[] responseBody
        ) {
            this.method = method;
            this.url = url;
            this.requestHeaders = requestHeaders;
            this.requestBody = requestBody;
            this.status = status;
            this.responseHeaders = responseHeaders;
            this.responseBody = responseBody;
        }
    }

    public static final class Wait {
        public final int afterStep;
        public final long ms;

        public Wait(int afterStep, long ms) {
            this.afterStep = afterStep;
            this.ms = ms;
        }
    }

    public static final class Plan {
        public final String url;
        public final String method;
        public final boolean resume;
        public final int chunks;
        public final String filename;

        public Plan(String url, String method, boolean resume, int chunks, String filename) {
            this.url = url;
            this.method = method;
            this.resume = resume;
            this.chunks = chunks;
            this.filename = filename;
        }
    }

    public final String operation;
    public final String plugin;
    public final String input;
    public final String environment;
    public final List<Step> steps = new ArrayList<>();
    public final List<Wait> waits = new ArrayList<>();
    public Plan plan;
    public Map<String, Object> outcome = new LinkedHashMap<>();

    private final Map<String, String> shaToFile;
    private final Map<String, Integer> shaToMediaLen;

    public HttpTape(
        String operation,
        String plugin,
        String input,
        String environment,
        Map<String, String> shaToFile,
        Map<String, Integer> shaToMediaLen
    ) {
        this.operation = operation;
        this.plugin = plugin;
        this.input = input;
        this.environment = environment;
        this.shaToFile = shaToFile;
        this.shaToMediaLen = shaToMediaLen;
    }

    public void addStep(Step step) {
        steps.add(step);
    }

    public void addWait(long ms) {
        if (ms > 0) {
            waits.add(new Wait(steps.size(), ms));
        }
    }

    public void recordPlan(Plan p) {
        this.plan = p;
    }

    public static String sha256Hex(byte[] data) {
        try {
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            byte[] digest = md.digest(data == null ? new byte[0] : data);
            StringBuilder sb = new StringBuilder(digest.length * 2);
            for (byte b : digest) {
                sb.append(String.format("%02x", b & 0xff));
            }
            return sb.toString();
        } catch (Exception e) {
            throw new IllegalStateException(e);
        }
    }

    public static Map<String, String> indexFixtureFiles(Path dir) throws IOException {
        Map<String, String> map = new LinkedHashMap<>();
        List<Path> files = new ArrayList<>();
        try (var stream = Files.list(dir)) {
            stream.filter(Files::isRegularFile).sorted().forEach(files::add);
        }
        for (Path p : files) {
            String name = p.getFileName().toString();
            if (name.equals("routes.txt")) {
                continue;
            }
            String sha = sha256Hex(Files.readAllBytes(p));
            map.putIfAbsent(sha, name);
        }
        return map;
    }

    public static byte[] syntheticMedia(int len) {
        byte[] b = new byte[len];
        for (int k = 0; k < len; k++) {
            b[k] = (byte) ((k * 31 + 7) % 251);
        }
        return b;
    }

    public void writeJson(Path file) throws IOException {
        Map<String, Object> root = new LinkedHashMap<>();
        root.put("version", VERSION);
        root.put("operation", operation);
        root.put("plugin", plugin);
        root.put("input", input);
        root.put("environment", environment);

        List<Object> stepList = new ArrayList<>();
        for (Step s : steps) {
            Map<String, Object> req = new LinkedHashMap<>();
            req.put("method", s.method);
            req.put("url", s.url);
            req.put("headers", pairList(s.requestHeaders));
            if (s.requestBody == null || s.requestBody.length == 0) {
                req.put("body", null);
            } else {
                req.put("body", new String(s.requestBody, StandardCharsets.UTF_8));
            }

            Map<String, Object> resp = new LinkedHashMap<>();
            resp.put("status", s.status);
            resp.put("headers", pairList(s.responseHeaders));
            byte[] rb = s.responseBody == null ? new byte[0] : s.responseBody;
            String sha = sha256Hex(rb);
            resp.put("body_sha256", sha);
            if (rb.length == 0) {
                resp.put("body_file", null);
            } else if (shaToFile.containsKey(sha)) {
                resp.put("body_file", shaToFile.get(sha));
            } else if (shaToMediaLen.containsKey(sha)) {
                resp.put("body_media_len", shaToMediaLen.get(sha));
            } else {
                resp.put("body_base64", Base64.getEncoder().encodeToString(rb));
            }

            Map<String, Object> entry = new LinkedHashMap<>();
            entry.put("request", req);
            entry.put("response", resp);
            stepList.add(entry);
        }
        root.put("steps", stepList);

        List<Object> waitList = new ArrayList<>();
        for (Wait w : waits) {
            Map<String, Object> wm = new LinkedHashMap<>();
            wm.put("after_step", w.afterStep);
            wm.put("ms", w.ms);
            waitList.add(wm);
        }
        root.put("waits_ms", waitList);
        root.put("outcome", outcome);

        Files.createDirectories(file.getParent());
        Files.writeString(file, toJson(root, 0) + "\n", StandardCharsets.UTF_8);
    }

    private static List<Object> pairList(List<String[]> pairs) {
        List<Object> out = new ArrayList<>(pairs.size());
        for (String[] kv : pairs) {
            List<Object> row = new ArrayList<>(2);
            row.add(kv[0]);
            row.add(kv[1]);
            out.add(row);
        }
        return out;
    }

    @SuppressWarnings("unchecked")
    public static String toJson(Object value, int indent) {
        if (value == null) {
            return "null";
        }
        if (value instanceof Boolean || value instanceof Number) {
            return value.toString();
        }
        if (value instanceof String) {
            return quote((String) value);
        }
        if (value instanceof Map<?, ?>) {
            Map<String, Object> map = (Map<String, Object>) value;
            if (map.isEmpty()) {
                return "{}";
            }
            StringBuilder sb = new StringBuilder("{\n");
            int idx = 0;
            for (Map.Entry<String, Object> e : map.entrySet()) {
                if (idx++ > 0) {
                    sb.append(",\n");
                }
                indent(sb, indent + 2);
                sb.append(quote(e.getKey())).append(": ").append(toJson(e.getValue(), indent + 2));
            }
            sb.append("\n");
            indent(sb, indent);
            sb.append("}");
            return sb.toString();
        }
        if (value instanceof List<?>) {
            List<?> list = (List<?>) value;
            if (list.isEmpty()) {
                return "[]";
            }
            boolean compact = list.size() == 2 && list.get(0) instanceof String && list.get(1) instanceof String;
            if (compact) {
                return "[" + quote((String) list.get(0)) + ", " + quote((String) list.get(1)) + "]";
            }
            StringBuilder sb = new StringBuilder("[\n");
            for (int i = 0; i < list.size(); i++) {
                if (i > 0) {
                    sb.append(",\n");
                }
                indent(sb, indent + 2);
                sb.append(toJson(list.get(i), indent + 2));
            }
            sb.append("\n");
            indent(sb, indent);
            sb.append("]");
            return sb.toString();
        }
        return quote(Objects.toString(value));
    }

    private static void indent(StringBuilder sb, int n) {
        for (int i = 0; i < n; i++) {
            sb.append(' ');
        }
    }

    private static String quote(String s) {
        StringBuilder sb = new StringBuilder(s.length() + 2);
        sb.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
            case '"':
                sb.append("\\\"");
                break;
            case '\\':
                sb.append("\\\\");
                break;
            case '\b':
                sb.append("\\b");
                break;
            case '\f':
                sb.append("\\f");
                break;
            case '\n':
                sb.append("\\n");
                break;
            case '\r':
                sb.append("\\r");
                break;
            case '\t':
                sb.append("\\t");
                break;
            default:
                if (c < 0x20) {
                    sb.append(String.format("\\u%04x", (int) c));
                } else {
                    sb.append(c);
                }
            }
        }
        sb.append('"');
        return sb.toString();
    }
}
