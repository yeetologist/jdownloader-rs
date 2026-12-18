import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.EOFException;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Random;
import java.util.zip.Deflater;
import java.util.zip.ZipException;
import org.appwork.utils.net.httpconnection.CountingInflaterInputStream;
import rustanything.RustAnythingJson;

public final class DeflateCases {
    private static String hex(byte[] bytes) {
        var sb = new StringBuilder();
        for (byte b : bytes) sb.append(String.format("%02x", b & 0xff));
        return sb.toString();
    }

    private static byte[] deflate(byte[] data, boolean raw, int level, int strategy, byte[] dictionary) {
        var deflater = new Deflater(level, raw);
        deflater.setStrategy(strategy);
        if (dictionary != null) deflater.setDictionary(dictionary);
        deflater.setInput(data);
        deflater.finish();
        var out = new ByteArrayOutputStream();
        var buf = new byte[97];
        while (!deflater.finished()) out.write(buf, 0, deflater.deflate(buf));
        deflater.end();
        return out.toByteArray();
    }

    private static void record(byte[] input) throws Exception {
        String result;
        String output = "";
        try (var in = new CountingInflaterInputStream(new ByteArrayInputStream(input))) {
            output = hex(in.readAllBytes());
            result = "ok";
        } catch (EOFException e) {
            result = "eof";
        } catch (ZipException e) {
            result = "zip";
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(hex(input), result, output)));
    }

    private static void variants(byte[] stream) throws Exception {
        record(stream);
        if (stream.length > 0) {
            record(Arrays.copyOf(stream, stream.length - 1));
            record(Arrays.copyOf(stream, stream.length / 2));
            var flipped = stream.clone();
            flipped[stream.length - 1] ^= 0x5a;
            record(flipped);
        }
        var trailing = Arrays.copyOf(stream, stream.length + 3);
        trailing[stream.length] = 7;
        record(trailing);
    }

    private static byte[] payload(Random rng) {
        int kind = rng.nextInt(3);
        var bytes = new byte[rng.nextInt(4) == 0 ? rng.nextInt(5000) : rng.nextInt(40)];
        if (kind == 0) rng.nextBytes(bytes);
        else for (int i = 0; i < bytes.length; i++) bytes[i] = (byte) ("ab .invalid\n".charAt(rng.nextInt(kind == 1 ? 2 : 12)));
        return bytes;
    }

    public static void main(String[] args) throws Exception {
        if (args.length == 0) {
            byte[][] payloads = {{}, "a".getBytes(StandardCharsets.UTF_8), "hello hello hello example.invalid".getBytes(StandardCharsets.UTF_8),
                "汉字😀".repeat(50).getBytes(StandardCharsets.UTF_8), new byte[17000]};
            for (byte[] p : payloads) for (boolean raw : new boolean[] {false, true}) for (int level : new int[] {0, 1, 9}) {
                variants(deflate(p, raw, level, Deflater.DEFAULT_STRATEGY, null));
            }
            for (byte[] p : payloads) variants(deflate(p, false, 6, Deflater.HUFFMAN_ONLY, "hello".getBytes(StandardCharsets.UTF_8)));
            byte[][] literal = {{}, {0x78}, {0x78, (byte) 0x9c}, {0x78, (byte) 0xbb, 0, 0, 0, 1}, {0x78, (byte) 0xbb, 0, 0}, {0x03, 0x00}, {0x01, 0x00, 0x00, (byte) 0xff, (byte) 0xff},
                {0x01, 0x00, 0x00, (byte) 0xff, (byte) 0xfe}, {(byte) 0xff, (byte) 0xff, (byte) 0xff}, {0x08, 0x1d, 0x03, 0x00}, {0x78, 0x01, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01}, {0x07}};
            for (byte[] l : literal) record(l);
        }
        var rng = new Random(args.length == 0 ? 160 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            byte[] stream = deflate(payload(rng), rng.nextBoolean(), rng.nextInt(10), rng.nextInt(3), rng.nextInt(8) == 0 ? new byte[] {1, 2} : null);
            switch (rng.nextInt(6)) {
                case 0 -> stream = Arrays.copyOf(stream, rng.nextInt(stream.length + 1));
                case 1 -> { if (stream.length > 0) stream[rng.nextInt(stream.length)] ^= (byte) (1 + rng.nextInt(255)); }
                case 2 -> { stream = new byte[rng.nextInt(12)]; rng.nextBytes(stream); }
                case 3 -> stream = Arrays.copyOf(stream, stream.length + rng.nextInt(5));
                default -> { }
            }
            record(stream);
        }
    }
}
