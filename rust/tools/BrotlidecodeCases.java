import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.util.Arrays;
import java.util.Random;
import jd.http.WrappedBrotliInputStream;
import rustanything.RustAnythingJson;

public final class BrotlidecodeCases {
    private static final class Bits {
        private final ByteArrayOutputStream out = new ByteArrayOutputStream();
        private int acc;
        private int used;

        void put(int value, int count) {
            for (int i = 0; i < count; i++) {
                acc |= ((value >>> i) & 1) << used;
                if (++used == 8) flush();
            }
        }

        void flush() {
            if (used > 0) out.write(acc);
            acc = 0;
            used = 0;
        }

        void raw(byte[] data) {
            flush();
            out.write(data, 0, data.length);
        }

        byte[] bytes() {
            flush();
            return out.toByteArray();
        }
    }

    private static String hex(byte[] bytes) {
        var sb = new StringBuilder();
        for (byte b : bytes) sb.append(String.format("%02x", b & 0xff));
        return sb.toString();
    }

    private static void record(byte[] input) {
        String status;
        String output;
        try (var in = new WrappedBrotliInputStream(new ByteArrayInputStream(input))) {
            var out = new ByteArrayOutputStream();
            byte[] buffer = new byte[97];
            int n;
            while ((n = in.read(buffer, 0, buffer.length)) != -1) out.write(buffer, 0, n);
            status = "ok";
            output = hex(out.toByteArray());
        } catch (Throwable e) {
            status = "error";
            output = "";
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(status, hex(input), output)));
    }

    private static void wbits(Bits bits, int wbits) {
        if (wbits == 16) {
            bits.put(0, 1);
        } else if (wbits >= 18) {
            bits.put(1, 1);
            bits.put(wbits - 17, 3);
        } else {
            bits.put(1, 1);
            bits.put(0, 3);
            bits.put(wbits == 17 ? 0 : wbits - 8, 3);
        }
    }

    private static void uncompressed(Bits bits, byte[] data) {
        bits.put(0, 1);
        bits.put(0, 2);
        bits.put(data.length - 1, 16);
        bits.put(1, 1);
        bits.raw(data);
    }

    private static void metadata(Bits bits, byte[] data) {
        bits.put(0, 1);
        bits.put(3, 2);
        bits.put(0, 1);
        if (data.length == 0) {
            bits.put(0, 2);
            bits.flush();
            return;
        }
        bits.put(1, 2);
        bits.put(data.length - 1, 8);
        bits.raw(data);
    }

    private static byte[] stream(int wbits, byte[][] blocks, boolean meta) {
        var bits = new Bits();
        wbits(bits, wbits);
        for (byte[] block : blocks) {
            if (meta) metadata(bits, new byte[] {7, 8});
            if (block.length > 0) uncompressed(bits, block);
        }
        bits.put(1, 1);
        bits.put(1, 1);
        return bits.bytes();
    }

    private static byte[] data(Random rng) {
        byte[] bytes = new byte[1 + (rng.nextInt(4) == 0 ? rng.nextInt(300) : rng.nextInt(12))];
        rng.nextBytes(bytes);
        return bytes;
    }

    private static byte[] mutate(Random rng, byte[] input) {
        switch (rng.nextInt(6)) {
            case 0:
                return Arrays.copyOf(input, rng.nextInt(input.length + 1));
            case 1: {
                byte[] copy = input.clone();
                copy[rng.nextInt(copy.length)] ^= (byte) (1 << rng.nextInt(8));
                return copy;
            }
            case 2: {
                byte[] copy = Arrays.copyOf(input, input.length + 1 + rng.nextInt(4));
                for (int i = input.length; i < copy.length; i++) copy[i] = (byte) rng.nextInt(256);
                return copy;
            }
            case 3: {
                byte[] copy = new byte[1 + rng.nextInt(24)];
                rng.nextBytes(copy);
                return copy;
            }
            default:
                return input;
        }
    }

    private static final int[] WBITS = {10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24};

    public static void main(String[] args) {
        if (args.length == 0) {
            byte[][] fixed = {
                {}, {6}, {0x3b}, {1}, {0x21}, {(byte) 0x81, 0x01}, {(byte) 0xff}, {0}, {6, 0}, {0x11, 0x01},
                "plain text".getBytes(java.nio.charset.StandardCharsets.UTF_8)
            };
            for (byte[] input : fixed) record(input);
            byte[] hello = "hello.invalid".getBytes(java.nio.charset.StandardCharsets.UTF_8);
            for (int w : WBITS) {
                record(stream(w, new byte[][] {hello}, false));
                record(stream(w, new byte[][] {}, true));
            }
            byte[] full = stream(22, new byte[][] {hello, {0, (byte) 0xff, '\r', '\n'}}, true);
            for (int cut = 0; cut <= full.length; cut++) record(Arrays.copyOf(full, cut));
            for (int i = 0; i < full.length; i++) {
                byte[] copy = full.clone();
                copy[i] ^= 0x40;
                record(copy);
            }
            byte[] large = new byte[70000];
            for (int i = 0; i < large.length; i++) large[i] = (byte) (i * 31);
            record(stream(24, new byte[][] {Arrays.copyOf(large, 65536), Arrays.copyOfRange(large, 65536, 70000)}, false));
        }
        var rng = new Random(args.length == 0 ? 16122032L : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            int count = rng.nextInt(4);
            byte[][] blocks = new byte[count][];
            for (int b = 0; b < count; b++) blocks[b] = data(rng);
            record(mutate(rng, stream(WBITS[rng.nextInt(WBITS.length)], blocks, rng.nextInt(3) == 0)));
        }
    }
}
