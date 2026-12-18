import java.awt.Color;
import java.util.Random;
import java.util.StringJoiner;
import jd.nutils.Colors;

public class Reference {
    static void row(int a, int b, int wa, int wb, int alpha, int[] channels) {
        int[] other = Colors.getRGB(b);
        StringJoiner out = new StringJoiner(" ");
        for (int n : new int[]{a, b, wa, wb, alpha, channels[0], channels[1], channels[2]}) {
            out.add(Integer.toString(n));
        }
        try {
            out.add(Integer.toString(Colors.getColor(new Color(a, true), alpha).getRGB()));
        } catch (IllegalArgumentException e) {
            out.add(e.toString().replace(' ', '_'));
        }
        try {
            out.add(Integer.toString(Colors.mixColors(a, b, wa, wb)));
        } catch (ArithmeticException e) {
            out.add(e.toString().replace(' ', '_'));
        }
        out.add(Integer.toString(Colors.mixColors(a, b)));
        for (float n : Colors.rgb2hsb(a)) out.add(Integer.toString(Float.floatToIntBits(n)));
        for (float n : Colors.rgb2hsb(channels[0], channels[1], channels[2])) {
            out.add(Integer.toString(Float.floatToIntBits(n)));
        }
        for (double n : new double[]{
            Colors.getColorDifference(a,b), Colors.getHueColorDifference(a,b),
            Colors.getHueColorDifference360(a,b), Colors.getSaturationColorDifference(a,b),
            Colors.getBrightnessColorDifference(a,b), Colors.getColorDifference(channels,other),
            Colors.getHueColorDifference(channels,other), Colors.getHueColorDifference360(channels,other),
            Colors.getSaturationColorDifference(channels,other), Colors.getBrightnessColorDifference(channels,other)
        }) out.add(Long.toString(Double.doubleToLongBits(n)));
        System.out.println(out);
    }

    public static void main(String[] args) {
        int[] palette = {0, -1, 0xff0000, 0x00ff00, 0x0000ff, 0x808080, 0xff0001, 0x80123456};
        for (int a : palette) for (int b : palette) row(a,b,3,1,50,Colors.getRGB(a));
        row(0, -1, 1, -1, -1, new int[]{-1,256,257});
        row(-1, 1, Integer.MIN_VALUE, Integer.MAX_VALUE, 101, new int[]{Integer.MIN_VALUE,0,Integer.MAX_VALUE});
        Random random = new Random(16122026);
        for (int i=0; i<1024; i++) {
            int a = random.nextInt();
            row(a, random.nextInt(), random.nextInt(), random.nextInt(), i%101, Colors.getRGB(a));
        }
    }
}
