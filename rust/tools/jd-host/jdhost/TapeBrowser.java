package jdhost;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.net.URL;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.function.Predicate;
import jd.http.Browser;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.http.URLConnectionAdapterDirectImpl;
import jd.plugins.Plugin;
import jd.plugins.PluginBrowser;
import org.appwork.utils.net.httpconnection.HTTPOutputStream;
import org.appwork.utils.net.httpconnection.HTTPProxy;

public final class TapeBrowser extends PluginBrowser<Plugin> {
    private final int port;
    private final Predicate<String> allowedHost;

    public TapeBrowser(Plugin plugin, int port, Predicate<String> allowedHost) {
        super(plugin);
        this.port = port;
        this.allowedHost = allowedHost;
    }

    @Override
    public Browser createNewBrowserInstance() {
        return createNewBrowserInstance(getWorkingPlugin());
    }

    @Override
    public Browser createNewBrowserInstance(Plugin plugin) {
        Plugin target = plugin != null ? plugin : getInitPlugin();
        TapeBrowser copy = new TapeBrowser(target, port, allowedHost);
        copy.setFollowRedirects(this.isFollowingRedirects());
        return copy;
    }

    @Override
    public URLConnectionAdapter createHTTPConnection(Request request, HTTPProxy proxy) throws IOException {
        URL logical = request.getURL();
        String host = logical.getHost().toLowerCase(Locale.ROOT);
        if (!allowedHost.test(host)) {
            throw new IOException("TapeBrowser rejected non-fixture host: " + host);
        }
        String file = logical.getFile();
        URL loopback = new URL("http://127.0.0.1:" + port + (file.isEmpty() ? "/" : file));
        URLConnectionAdapterDirectImpl delegate = new URLConnectionAdapterDirectImpl(loopback);
        TapeConnection handler = new TapeConnection(delegate, logical);
        URLConnectionAdapter wrapped = (URLConnectionAdapter) Proxy.newProxyInstance(
            URLConnectionAdapter.class.getClassLoader(),
            new Class<?>[] { URLConnectionAdapter.class },
            handler
        );
        handler.self = wrapped;
        return wrapped;
    }

    private static final class TapeConnection implements InvocationHandler {
        private final URLConnectionAdapterDirectImpl delegate;
        private final URL logicalUrl;
        private URLConnectionAdapter self;
        private final ByteArrayOutputStream requestBody = new ByteArrayOutputStream();
        private OutputStream wrappedOut;
        private InputStream currentIn;
        private byte[] capturedResponseBody;
        private HttpTape.Step recordedStep;
        private boolean responseFinalized;

        TapeConnection(URLConnectionAdapterDirectImpl delegate, URL logicalUrl) {
            this.delegate = delegate;
            this.logicalUrl = logicalUrl;
        }

        private void ensureStepRecorded() {
            if (recordedStep != null) {
                return;
            }
            HttpTape tape = HttpTape.current();
            if (tape == null) {
                return;
            }
            String method = delegate.getRequestMethod() != null ? delegate.getRequestMethod().name() : "GET";
            List<String[]> reqHeaders = new ArrayList<>();
            Map<String, String> props = delegate.getRequestProperties();
            if (props != null) {
                for (Map.Entry<String, String> e : props.entrySet()) {
                    if (e.getKey() == null || e.getValue() == null) {
                        continue;
                    }
                    String k = e.getKey().toLowerCase(Locale.ROOT);
                    if (k.equals("host")) {
                        continue;
                    }
                    reqHeaders.add(new String[] { k, e.getValue() });
                }
            }
            List<String[]> respHeaders = new ArrayList<>();
            Map<String, List<String>> fields = delegate.getHeaderFields();
            if (fields != null) {
                for (Map.Entry<String, List<String>> e : fields.entrySet()) {
                    if (e.getKey() == null || e.getValue() == null) {
                        continue;
                    }
                    String k = e.getKey().toLowerCase(Locale.ROOT);
                    if (k.equals("date") || k.equals("content-length") || k.equals("transfer-encoding")) {
                        continue;
                    }
                    for (String v : e.getValue()) {
                        respHeaders.add(new String[] { k, v });
                    }
                }
            }
            byte[] reqBytes = requestBody.toByteArray();
            recordedStep = new HttpTape.Step(
                method,
                logicalUrl.toExternalForm(),
                reqHeaders,
                reqBytes.length == 0 ? null : reqBytes,
                delegate.getResponseCode(),
                respHeaders,
                capturedResponseBody != null ? capturedResponseBody : new byte[0]
            );
            tape.addStep(recordedStep);
        }

        private InputStream captureInputStream() throws IOException {
            if (!responseFinalized) {
                responseFinalized = true;
                ensureStepRecorded();
            }
            if (currentIn == null) {
                InputStream raw = delegate.getInputStream();
                capturedResponseBody = raw == null ? new byte[0] : raw.readAllBytes();
                if (recordedStep != null) {
                    recordedStep.responseBody = capturedResponseBody;
                }
                currentIn = new ByteArrayInputStream(capturedResponseBody);
            }
            return currentIn;
        }

        @Override
        public Object invoke(Object proxy, Method method, Object[] args) throws Throwable {
            String name = method.getName();
            if (name.equals("getURL") && (args == null || args.length == 0)) {
                return logicalUrl;
            }
            if (name.equals("getOutputStream") && (args == null || args.length == 0)) {
                if (wrappedOut == null) {
                    OutputStream raw = delegate.getOutputStream();
                    OutputStream tee = new OutputStream() {
                        @Override
                        public void write(int b) throws IOException {
                            requestBody.write(b);
                            raw.write(b);
                        }

                        @Override
                        public void write(byte[] b, int off, int len) throws IOException {
                            requestBody.write(b, off, len);
                            raw.write(b, off, len);
                        }

                        @Override
                        public void flush() throws IOException {
                            raw.flush();
                        }

                        @Override
                        public void close() throws IOException {
                            raw.close();
                        }
                    };
                    wrappedOut = new HTTPOutputStream(tee) {
                        @Override
                        public boolean isClosingAllowed() {
                            return raw instanceof HTTPOutputStream ? ((HTTPOutputStream) raw).isClosingAllowed() : super.isClosingAllowed();
                        }

                        @Override
                        public void setClosingAllowed(boolean allowed) {
                            if (raw instanceof HTTPOutputStream) {
                                ((HTTPOutputStream) raw).setClosingAllowed(allowed);
                            } else {
                                super.setClosingAllowed(allowed);
                            }
                        }

                        @Override
                        public void forceClose() throws IOException {
                            if (raw instanceof HTTPOutputStream) {
                                ((HTTPOutputStream) raw).forceClose();
                            } else {
                                super.forceClose();
                            }
                        }
                    };
                }
                return wrappedOut;
            }
            if (name.equals("getInputStream") && (args == null || args.length == 0)) {
                return captureInputStream();
            }
            if (name.equals("setInputStream") && args != null && args.length == 1) {
                InputStream prev = currentIn;
                currentIn = (InputStream) args[0];
                return prev;
            }
            if (name.equals("peek") && args != null && args.length == 1) {
                return URLConnectionAdapterDirectImpl.peek(self, (Integer) args[0]);
            }
            if (name.equals("finalizeConnect") && (args == null || args.length == 0)) {
                try {
                    Object res = method.invoke(delegate, args);
                    responseFinalized = true;
                    ensureStepRecorded();
                    return res;
                } catch (InvocationTargetException e) {
                    throw e.getCause();
                }
            }
            if (name.equals("connect") && (args == null || args.length == 0)) {
                try {
                    Object res = method.invoke(delegate, args);
                    if (delegate.getResponseCode() > 0) {
                        responseFinalized = true;
                        ensureStepRecorded();
                    }
                    return res;
                } catch (InvocationTargetException e) {
                    throw e.getCause();
                }
            }
            if (name.equals("disconnect") && (args == null || args.length == 0)) {
                if (recordedStep != null && capturedResponseBody == null && delegate.getResponseCode() >= 200 && delegate.getResponseCode() < 300) {
                    try {
                        captureInputStream();
                    } catch (IOException ignore) {
                    }
                }
            }
            try {
                return method.invoke(delegate, args);
            } catch (InvocationTargetException e) {
                throw e.getCause();
            }
        }
    }
}
