import androidx.compose.ui.unit.fontscaling.FontScaleConverter;
import androidx.compose.ui.unit.fontscaling.FontScaleConverterFactory;

/**
 * Valores de referencia de androidx FontScaleConverterFactory (ui-unit 1.13.0)
 * para apps/uihost/src/test/resources/fontscale-golden.txt.
 *
 * Se ejecuta en la JVM con classes.jar de ui-unit-android 1.13.0, kotlin-stdlib
 * y collection-jvm (ver tests/reference/tools/fontscale-golden.sh).
 */
public class FontScaleGolden {
    public static void main(String[] a) {
        float[] scales = {0.85f, 1f, 1.02f, 1.03f, 1.05f, 1.1f, 1.15f, 1.2f, 1.3f, 1.4f, 1.5f, 1.65f, 1.8f, 1.9f, 2f, 2.5f, 3.2f};
        float[] sps = {-14f, 0f, 5f, 8f, 9f, 11f, 12f, 14f, 16f, 18f, 22f, 24f, 28f, 30f, 32f, 36f, 45f, 57f, 100f, 150f};
        StringBuilder sb = new StringBuilder();
        sb.append("# escala sp dp(spToDp) sp(dpToSp de dp) activo\n");
        for (float s : scales) {
            boolean active = FontScaleConverterFactory.INSTANCE.isNonLinearFontScalingActive(s);
            FontScaleConverter c = FontScaleConverterFactory.INSTANCE.forScale(s);
            for (float sp : sps) {
                float dp = c == null ? sp * s : c.convertSpToDp(sp);
                float back = c == null ? dp / s : c.convertDpToSp(dp);
                sb.append(Float.floatToIntBits(s)).append(' ')
                  .append(Float.floatToIntBits(sp)).append(' ')
                  .append(Float.floatToIntBits(dp)).append(' ')
                  .append(Float.floatToIntBits(back)).append(' ')
                  .append(active ? 1 : 0).append("   # ")
                  .append(s).append(' ').append(sp).append(" -> ").append(dp).append(" -> ").append(back).append('\n');
            }
        }
        System.out.print(sb);
    }
}
