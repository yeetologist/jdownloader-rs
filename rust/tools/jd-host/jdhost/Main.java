package jdhost;

import java.nio.file.Path;
import java.nio.file.Paths;

public final class Main {
    public static void main(String[] args) {
        int code = 0;
        try {
            if (args.length < 3) {
                System.err.println("usage: jdhost.Main <family> <fixtures-dir> <out-dir>");
                code = 2;
            } else {
                String family = args[0];
                Path fixtures = Paths.get(args[1]).toAbsolutePath();
                Path out = Paths.get(args[2]).toAbsolutePath();
                if (!"xfs".equals(family)) {
                    System.err.println("unsupported family: " + family);
                    code = 2;
                } else {
                    new XfsHost(fixtures, out).recordAll();
                }
            }
        } catch (Throwable t) {
            t.printStackTrace(System.err);
            code = 1;
        } finally {
            System.exit(code);
        }
    }
}
