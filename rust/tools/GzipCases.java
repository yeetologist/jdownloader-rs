import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.Random;
import java.util.zip.CRC32;
import java.util.zip.GZIPOutputStream;
import org.appwork.utils.net.httpconnection.CountingGZIPInputStream;

public final class GzipCases {
    private static PrintStream output;

    private static String hex(byte[] bytes) {
        StringBuilder text = new StringBuilder();
        for (byte value : bytes) {
            text.append(String.format("%02x", value & 0xff));
        }
        return text.toString();
    }

    private static String quote(String value) {
        return "\"" + value.replace("\\", "\\\\").replace("\"", "\\\"") + "\"";
    }

    private static byte[] gzip(byte[] payload, boolean syncFlush) throws IOException {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        try (GZIPOutputStream stream = new GZIPOutputStream(bytes, 64, syncFlush)) {
            int half = payload.length / 2;
            stream.write(payload, 0, half);
            if (syncFlush) {
                stream.flush();
            }
            stream.write(payload, half, payload.length - half);
        }
        return bytes.toByteArray();
    }

    private static byte[] concat(byte[]... parts) {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        for (byte[] part : parts) {
            bytes.writeBytes(part);
        }
        return bytes.toByteArray();
    }

    private static byte[] header(int flags, byte[] extra, String name, String comment, boolean badCrc) {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        bytes.writeBytes(new byte[] {0x1f, (byte) 0x8b, 8, (byte) flags, 0, 0, 0, 0, 0, (byte) 0xff});
        if ((flags & 4) != 0) {
            bytes.write(extra.length & 0xff);
            bytes.write(extra.length >> 8);
            bytes.writeBytes(extra);
        }
        if ((flags & 8) != 0) {
            bytes.writeBytes(name.getBytes(StandardCharsets.ISO_8859_1));
            bytes.write(0);
        }
        if ((flags & 16) != 0) {
            bytes.writeBytes(comment.getBytes(StandardCharsets.ISO_8859_1));
            bytes.write(0);
        }
        if ((flags & 2) != 0) {
            CRC32 crc = new CRC32();
            crc.update(bytes.toByteArray());
            int value = (int) crc.getValue() ^ (badCrc ? 1 : 0);
            bytes.write(value & 0xff);
            bytes.write((value >> 8) & 0xff);
        }
        return bytes.toByteArray();
    }

    private static byte[] custom(byte[] payload, int flags, boolean badCrc) throws IOException {
        byte[] plain = gzip(payload, false);
        byte[] head = header(flags, new byte[] {1, 2, 3}, "name.invalid", "synthetic", badCrc);
        byte[] body = new byte[plain.length - 10];
        System.arraycopy(plain, 10, body, 0, body.length);
        return concat(head, body);
    }

    private static void emit(byte[] input) {
        String result;
        try (CountingGZIPInputStream stream = new CountingGZIPInputStream(new ByteArrayInputStream(input))) {
            result = "[" + quote(hex(input)) + ",\"ok\"," + quote(hex(stream.readAllBytes())) + "]";
        } catch (Exception error) {
            String message = error.getClass().getSimpleName() + ":" + error.getMessage();
            result = "[" + quote(hex(input)) + ",\"error\"," + quote(message) + "]";
        }
        output.println(result);
    }

    private static byte[] payload(Random random) {
        int length = random.nextInt(4) == 0 ? 0 : random.nextInt(600);
        byte[] bytes = new byte[length];
        if (random.nextBoolean()) {
            random.nextBytes(bytes);
        } else {
            for (int index = 0; index < length; index++) {
                bytes[index] = (byte) ("ab .invalid\n".charAt(random.nextInt(12)));
            }
        }
        return bytes;
    }

    private static byte[] mutate(Random random) throws IOException {
        byte[] base = random.nextInt(5) == 0
                ? custom(payload(random), random.nextInt(32), random.nextInt(4) == 0)
                : gzip(payload(random), random.nextBoolean());
        switch (random.nextInt(9)) {
            case 0:
                return base;
            case 1:
                return concat(base, gzip(payload(random), random.nextBoolean()));
            case 2: {
                byte[] tail = new byte[random.nextInt(30)];
                random.nextBytes(tail);
                if (tail.length > 1 && random.nextBoolean()) {
                    tail[0] = 0x1f;
                    tail[1] = (byte) 0x8b;
                }
                return concat(base, tail);
            }
            case 3: {
                byte[] cut = new byte[random.nextInt(base.length)];
                System.arraycopy(base, 0, cut, 0, cut.length);
                return cut;
            }
            case 4:
            case 5: {
                byte[] copy = base.clone();
                copy[random.nextInt(copy.length)] ^= (byte) (1 << random.nextInt(8));
                return copy;
            }
            case 6: {
                byte[] copy = base.clone();
                copy[copy.length - 1 - random.nextInt(8)] ^= 0x40;
                return copy;
            }
            case 7:
                return concat(base, base, gzip(payload(random), false));
            default: {
                byte[] copy = base.clone();
                copy[2 + random.nextInt(2)] = (byte) random.nextInt(256);
                return copy;
            }
        }
    }

    private static void fixed() throws IOException {
        byte[] text = "synthetic payload a.invalid".getBytes(StandardCharsets.UTF_8);
        byte[] one = gzip(text, false);
        emit(new byte[0]);
        emit(new byte[] {0x1f});
        emit(new byte[] {0x1f, (byte) 0x8b});
        emit(new byte[] {0x1f, (byte) 0x8c, 8, 0, 0, 0, 0, 0, 0, 0});
        emit(new byte[] {0x1f, (byte) 0x8b, 7, 0, 0, 0, 0, 0, 0, 0});
        emit(one);
        emit(gzip(new byte[0], false));
        emit(gzip(text, true));
        emit(concat(one, gzip(new byte[0], false), one));
        emit(concat(one, new byte[] {0}));
        emit(concat(one, new byte[] {0x1f, (byte) 0x8b}));
        emit(concat(one, new byte[] {0x1f, (byte) 0x8b, 9, 0, 0, 0, 0, 0, 0, 0}));
        emit(concat(one, new byte[] {0x1f, (byte) 0x8b, 8, 0, 0, 0, 0, 0, 0, 0}));
        emit(concat(one, new byte[] {0x1f, (byte) 0x8b, 8, 0, 0, 0, 0, 0, 0, 0, 3, 0}));
        for (int flags = 0; flags < 32; flags++) {
            emit(custom(text, flags, false));
            emit(custom(text, flags, true));
        }
        for (int cut = 0; cut < one.length; cut++) {
            byte[] part = new byte[cut];
            System.arraycopy(one, 0, part, 0, cut);
            emit(part);
        }
        for (int index = 0; index < one.length; index++) {
            byte[] copy = one.clone();
            copy[index] ^= (byte) 0x81;
            emit(copy);
        }
        emit(new byte[] {0x1f, (byte) 0x8b, 8, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0});
        emit(new byte[] {0x1f, (byte) 0x8b, 8, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 1, 0, 0, 0});
        Random random = new Random(20190320L);
        for (int index = 0; index < 256; index++) {
            emit(mutate(random));
        }
    }

    public static void main(String[] args) throws IOException {
        output = new PrintStream(new java.io.FileOutputStream(java.io.FileDescriptor.out), true, "UTF-8");
        System.setOut(System.err);
        if (args.length == 0) {
            fixed();
            return;
        }
        Random random = new Random(Long.parseLong(args[0]));
        for (int index = 0; index < 256; index++) {
            emit(mutate(random));
        }
    }
}
