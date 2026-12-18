import org.appwork.utils.BinaryLogic;
import java.util.Random;

public class Membership {
    static void check(int mask, int... flags) {
        System.out.printf("%d %b %b %b", mask, BinaryLogic.containsAll(mask, flags),
            BinaryLogic.containsNone(mask, flags), BinaryLogic.containsSome(mask, flags));
        for (int flag : flags) System.out.print(" " + flag);
        System.out.println();
    }

    public static void main(String[] args) {
        check(0);
        check(-1);
        check(-1, 0);
        check(13, 1, 8, 4);
        check(9, 4, 2);
        check(1, 3, 5);
        check(1, 3, 4);
        check(8, 8, 8, 0);
        check(Integer.MIN_VALUE, -1, Integer.MIN_VALUE);
        check(Integer.MAX_VALUE, Integer.MIN_VALUE);
        Random random = new Random(16122044);
        for (int i = 0; i < 1024; i++) {
            int[] flags = new int[random.nextInt(10)];
            for (int j = 0; j < flags.length; j++) {
                flags[j] = random.nextBoolean() ? random.nextInt() : 1 << random.nextInt(32);
            }
            check(random.nextInt(), flags);
        }
    }
}
