import jd.utils.EditDistance;

public final class DistanceWorkload {
    public static void main(String[] args) {
        String[] keys = {"filename", "file_name", "downloadLink", "download_url", "fileSize", "fileId"};
        long checksum = 0;
        for (int round = 0; round < 1000000; round++) {
            for (String key : keys) {
                checksum += EditDistance.getLevenshteinDistance(keys[round % keys.length], key);
            }
        }
        System.out.println(checksum);
    }
}
