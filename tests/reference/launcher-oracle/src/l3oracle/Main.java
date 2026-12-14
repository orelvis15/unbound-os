/*
 * Copyright 2026 The Unbound OS Authors
 * SPDX-License-Identifier: Apache-2.0
 *
 * appComparator() reproduce AppInfoComparator.compare y getTitleMatchResult()
 * e isSearchableApp() reproducen DefaultAppSearchAlgorithm de Launcher3
 * (Copyright 2015 The Android Open Source Project, Apache-2.0; GrapheneOS
 * platform_packages_apps_Launcher3 e3be6e904c587478030223d378af71462b85306b):
 *   src/com/android/launcher3/allapps/AppInfoComparator.java
 *   src/com/android/launcher3/allapps/search/DefaultAppSearchAlgorithm.java
 * Sobre registros planos, sin Context ni UserCache.
 */
package l3oracle;

import android.content.ComponentName;
import android.icu.lang.UCharacter;
import android.icu.text.RuleBasedCollator;
import android.icu.util.LocaleData;
import android.icu.util.ULocale;
import android.icu.util.VersionInfo;

import com.android.launcher3.search.StringMatcherUtility;
import com.android.launcher3.search.StringMatcherUtility.StringMatcher;
import com.android.launcher3.search.StringMatcherUtility.StringMatcherSpace;
import com.android.launcher3.util.IntArray;
import com.android.launcher3.util.LabelComparator;

import java.io.BufferedReader;
import java.io.BufferedWriter;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.io.Writer;
import java.nio.charset.StandardCharsets;
import java.text.Collator;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;
import java.util.function.IntUnaryOperator;

/**
 * Oráculo de Launcher3 en el dispositivo. Modos:
 *   info [locale...]              versiones de ICU y atributos del intercalador
 *   normalization                 idiomas con la normalización activada
 *   probe OUT                     propiedades por punto de código
 *   run CORPUS LOCALE OUT         todas las funciones sobre el corpus
 * Las cadenas viajan como unidades UTF-16 en hexadecimal (4 dígitos cada una)
 * para conservar los sustitutos sueltos.
 */
public final class Main {
    private static final String[] LOCALES =
            {"en-US", "es-ES", "tr-TR", "de-DE", "lt-LT", "zh-CN", "ja-JP", "ar"};
    // DefaultAppSearchAlgorithm.MAX_RESULTS_COUNT
    private static final int MAX_RESULTS_COUNT = 5;
    // AlphabeticalAppsList.PRIVATE_SPACE_PACKAGE
    private static final String PRIVATE_SPACE_PACKAGE = "com.android.privatespace";

    /** Registro plano con lo que AppInfoComparator y la búsqueda leen de AppInfo. */
    static final class App {
        int id;
        String title;
        ComponentName componentName;
        long userSerial;
        boolean isOwnUser;
        char kind; // m: principal, w: trabajo, p: privado, c: otro perfil
        boolean unlocked;
        boolean quiet;
    }

    static final class Corpus {
        final List<String> labels = new ArrayList<>();
        final List<String> queries = new ArrayList<>();
        final List<App> apps = new ArrayList<>();
    }

    public static void main(String[] args) throws Exception {
        switch (args[0]) {
            case "info":
                info(args.length > 1 ? java.util.Arrays.copyOfRange(args, 1, args.length) : LOCALES);
                break;
            case "probe":
                probe(args[1]);
                break;
            case "normalization":
                normalization();
                break;
            case "run":
                run(args[1], args[2], args[3]);
                break;
            default:
                throw new IllegalArgumentException("modo desconocido: " + args[0]);
        }
    }

    // ---------------------------------------------------------------- info

    private static void info(String[] locales) {
        System.out.println("icu " + VersionInfo.ICU_VERSION);
        System.out.println("unicode " + UCharacter.getUnicodeVersion());
        System.out.println("cldr " + LocaleData.getCLDRVersion());
        for (String tag : locales) {
            Locale.setDefault(Locale.forLanguageTag(tag));
            Collator c = Collator.getInstance();
            RuleBasedCollator r = (RuleBasedCollator)
                    android.icu.text.Collator.getInstance(ULocale.forLanguageTag(tag));
            System.out.println("collator " + tag
                    + " strength=" + c.getStrength()
                    + " decomposition=" + c.getDecomposition()
                    + " alternate_shifted=" + r.isAlternateHandlingShifted()
                    + " french=" + r.isFrenchCollation()
                    + " upper_first=" + r.isUpperCaseFirst()
                    + " lower_first=" + r.isLowerCaseFirst()
                    + " case_level=" + r.isCaseLevel()
                    + " numeric=" + r.getNumericCollation()
                    + " max_variable=" + r.getMaxVariable()
                    + " reorder=" + java.util.Arrays.toString(r.getReorderCodes())
                    + " a_vs_hiragana_a=" + c.compare("a", "\u3042")
                    + " icu_a_vs_hiragana_a=" + r.compare("a", "\u3042")
                    + " rules=" + r.getRules().length());
        }
    }

    /**
     * Idiomas cuyo intercalador por defecto activa la normalización
     * ([normalization on] en su personalización de CLDR).
     */
    private static void normalization() {
        for (ULocale l : android.icu.text.Collator.getAvailableULocales()) {
            android.icu.text.Collator c = android.icu.text.Collator.getInstance(l);
            System.out.println("decomposition " + l.toLanguageTag() + " "
                    + (c.getDecomposition() == android.icu.text.Collator.CANONICAL_DECOMPOSITION
                            ? 1 : 0));
        }
    }

    // --------------------------------------------------------------- probe

    private static void probe(String out) throws IOException {
        try (Writer w = writer(out)) {
            w.write("#type\n");
            rle(w, 0x110000, Character::getType);
            w.write("#alnum\n");
            rle(w, 0x110000, cp -> Character.isLetterOrDigit(cp) ? 1 : 0);
            w.write("#han\n");
            rle(w, 0x110000, cp -> Character.UnicodeScript.of(cp)
                    == Character.UnicodeScript.HAN ? 1 : 0);
            w.write("#lower_c\n");
            rle(w, 0x10000, c -> Character.isLowerCase((char) c) ? 1 : 0);
            w.write("#upper_c\n");
            rle(w, 0x10000, c -> Character.isUpperCase((char) c) ? 1 : 0);
            w.write("#title_c\n");
            rle(w, 0x10000, c -> Character.isTitleCase((char) c) ? 1 : 0);
            w.write("#tolower_c\n");
            for (int c = 0; c < 0x10000; c++) {
                char l = Character.toLowerCase((char) c);
                if (l != c) {
                    w.write(Integer.toHexString(c) + " " + Integer.toHexString(l) + "\n");
                }
            }
            for (String tag : new String[] {"en", "tr", "lt"}) {
                Locale loc = Locale.forLanguageTag(tag);
                w.write("#tolower_" + tag + "\n");
                for (int cp = 0; cp < 0x110000; cp++) {
                    String s = new String(Character.toChars(cp));
                    String l = s.toLowerCase(loc);
                    if (!l.equals(s)) {
                        w.write(Integer.toHexString(cp) + " " + hex(l) + "\n");
                    }
                }
            }
        }
    }

    private static void rle(Writer w, int end, IntUnaryOperator f) throws IOException {
        int last = Integer.MIN_VALUE;
        for (int cp = 0; cp < end; cp++) {
            int v = f.applyAsInt(cp);
            if (v != last) {
                w.write(Integer.toHexString(cp) + " " + v + "\n");
                last = v;
            }
        }
    }

    // ----------------------------------------------------------------- run

    private static void run(String corpusPath, String tag, String out) throws IOException {
        Locale.setDefault(Locale.forLanguageTag(tag));
        Corpus c = readCorpus(corpusPath);
        StringMatcher matcher = StringMatcher.getInstance();
        StringMatcherSpace matcherSpace = StringMatcherSpace.getInstance();
        LabelComparator labelComparator = new LabelComparator();
        Comparator<App> appComparator = appComparator(labelComparator);
        int nl = c.labels.size();
        int na = c.apps.size();
        try (Writer w = writer(out)) {
            long t = System.nanoTime();
            w.write("#lower\n");
            for (String s : c.labels) {
                w.write(hex(s.toLowerCase()) + "\n");
            }
            for (String s : c.queries) {
                w.write(hex(s.toLowerCase()) + "\n");
            }
            t = lap("lower", t);

            w.write("#breaks\n");
            for (String s : c.labels) {
                w.write(join(StringMatcherUtility.getListOfBreakpoints(s, matcher)) + "\n");
            }
            w.write("#breaks_space\n");
            for (String s : c.labels) {
                w.write(join(StringMatcherUtility.getListOfBreakpoints(s, matcherSpace)) + "\n");
            }
            t = lap("breaks", t);

            StringBuilder sb = new StringBuilder();
            w.write("#matches\n");
            for (String q : c.queries) {
                sb.setLength(0);
                for (String l : c.labels) {
                    sb.append(StringMatcherUtility.matches(q, l, matcher) ? '1' : '0');
                }
                w.write(sb.append('\n').toString());
            }
            t = lap("matches", t);
            w.write("#matches_space\n");
            for (String q : c.queries) {
                sb.setLength(0);
                for (String l : c.labels) {
                    sb.append(StringMatcherUtility.matches(q, l, matcherSpace) ? '1' : '0');
                }
                w.write(sb.append('\n').toString());
            }
            t = lap("matches_space", t);

            w.write("#label_cmp\n");
            for (int i = 0; i < nl; i++) {
                sb.setLength(0);
                String a = c.labels.get(i);
                for (int j = i + 1; j < nl; j++) {
                    sb.append(sign(labelComparator.compare(a, c.labels.get(j))));
                }
                w.write(sb.append('\n').toString());
            }
            t = lap("label_cmp", t);

            w.write("#app_cmp\n");
            for (int i = 0; i < na; i++) {
                sb.setLength(0);
                App a = c.apps.get(i);
                for (int j = 0; j < na; j++) {
                    if (j != i) {
                        sb.append(sign(appComparator.compare(a, c.apps.get(j))));
                    }
                }
                w.write(sb.append('\n').toString());
            }
            t = lap("app_cmp", t);

            List<App> sorted = new ArrayList<>(c.apps);
            sorted.sort(appComparator);
            w.write("#sorted\n");
            sb.setLength(0);
            for (App a : sorted) {
                if (sb.length() > 0) {
                    sb.append(',');
                }
                sb.append(a.id);
            }
            w.write(sb.append('\n').toString());
            t = lap("sorted", t);

            List<App> searchable = new ArrayList<>();
            for (App a : sorted) {
                if (isSearchableApp(a)) {
                    searchable.add(a);
                }
            }
            w.write("#search\n");
            for (String q : c.queries) {
                sb.setLength(0);
                for (App a : getTitleMatchResult(searchable, q)) {
                    if (sb.length() > 0) {
                        sb.append(',');
                    }
                    sb.append(a.id);
                }
                w.write(sb.append('\n').toString());
            }
            lap("search", t);
        }
    }

    /** AppInfoComparator.compare sobre {@link App}. */
    private static Comparator<App> appComparator(LabelComparator labelComparator) {
        return (a, b) -> {
            // Order by the title in the current locale
            int result = labelComparator.compare(getSortingTitle(a), getSortingTitle(b));
            if (result != 0) {
                return result;
            }

            // If labels are same, compare component names
            result = a.componentName.compareTo(b.componentName);
            if (result != 0) {
                return result;
            }

            if (a.isOwnUser) {
                return -1;
            } else {
                Long aUserSerial = a.userSerial;
                Long bUserSerial = b.userSerial;
                return aUserSerial.compareTo(bUserSerial);
            }
        };
    }

    /** AppInfoComparator.getSortingTitle con appTitle vacío: el título o "". */
    private static String getSortingTitle(App info) {
        if (info.title != null) {
            return info.title;
        }
        return "";
    }

    /** DefaultAppSearchAlgorithm.getTitleMatchResult. */
    private static ArrayList<App> getTitleMatchResult(List<App> apps, String query) {
        final String queryTextLower = query.toLowerCase();
        final ArrayList<App> result = new ArrayList<>();
        StringMatcherUtility.StringMatcher matcher =
                StringMatcherUtility.StringMatcher.getInstance();

        int resultCount = 0;
        int total = apps.size();
        for (int i = 0; i < total && resultCount < MAX_RESULTS_COUNT; i++) {
            App info = apps.get(i);
            if (StringMatcherUtility.matches(queryTextLower, info.title, matcher)) {
                result.add(info);
                resultCount++;
            }
        }
        return result;
    }

    /** DefaultAppSearchAlgorithm.isSearchableApp con los indicadores del perfil. */
    private static boolean isSearchableApp(App info) {
        boolean isPrivate = info.kind == 'p';
        boolean isWork = info.kind == 'w';
        return !PRIVATE_SPACE_PACKAGE.equals(info.componentName.getPackageName())
                && (!(isPrivate || isWork) || (info.unlocked && !info.quiet));
    }

    // ------------------------------------------------------------ utilities

    private static long lap(String what, long t0) {
        long t1 = System.nanoTime();
        System.err.println("time " + what + " " + ((t1 - t0) / 1_000_000) + " ms");
        return t1;
    }

    private static char sign(int v) {
        return v < 0 ? '<' : (v > 0 ? '>' : '=');
    }

    private static String join(IntArray a) {
        StringBuilder sb = new StringBuilder();
        int[] v = a.toArray();
        for (int i = 0; i < v.length; i++) {
            if (i > 0) {
                sb.append(',');
            }
            sb.append(v[i]);
        }
        return sb.toString();
    }

    private static final char[] HEX = "0123456789abcdef".toCharArray();

    private static String hex(String s) {
        char[] out = new char[s.length() * 4];
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            out[4 * i] = HEX[(c >> 12) & 0xF];
            out[4 * i + 1] = HEX[(c >> 8) & 0xF];
            out[4 * i + 2] = HEX[(c >> 4) & 0xF];
            out[4 * i + 3] = HEX[c & 0xF];
        }
        return new String(out);
    }

    private static String unhex(String h) {
        if (h.equals("-")) {
            return "";
        }
        char[] out = new char[h.length() / 4];
        for (int i = 0; i < out.length; i++) {
            out[i] = (char) Integer.parseInt(h.substring(4 * i, 4 * i + 4), 16);
        }
        return new String(out);
    }

    private static Writer writer(String path) throws IOException {
        return new BufferedWriter(new OutputStreamWriter(
                new FileOutputStream(path), StandardCharsets.UTF_8), 1 << 20);
    }

    /**
     * Formato del corpus (ASCII):
     *   L3CORPUS 1
     *   labels N      y N líneas hex
     *   queries M     y M líneas hex
     *   apps K        y K líneas "etiqueta paquete clase serie propio tipo desbloqueado silencio"
     *   end
     */
    private static Corpus readCorpus(String path) throws IOException {
        Corpus c = new Corpus();
        try (BufferedReader r = new BufferedReader(new InputStreamReader(
                new FileInputStream(path), StandardCharsets.US_ASCII))) {
            if (!"L3CORPUS 1".equals(r.readLine())) {
                throw new IOException("cabecera de corpus inválida");
            }
            int n = count(r.readLine(), "labels");
            for (int i = 0; i < n; i++) {
                c.labels.add(unhex(r.readLine()));
            }
            n = count(r.readLine(), "queries");
            for (int i = 0; i < n; i++) {
                c.queries.add(unhex(r.readLine()));
            }
            n = count(r.readLine(), "apps");
            for (int i = 0; i < n; i++) {
                String[] f = r.readLine().split(" ");
                App a = new App();
                a.id = i;
                a.title = c.labels.get(Integer.parseInt(f[0]));
                a.componentName = new ComponentName(unhex(f[1]), unhex(f[2]));
                a.userSerial = Long.parseLong(f[3]);
                a.isOwnUser = f[4].equals("1");
                a.kind = f[5].charAt(0);
                a.unlocked = f[6].equals("1");
                a.quiet = f[7].equals("1");
                c.apps.add(a);
            }
            if (!"end".equals(r.readLine())) {
                throw new IOException("corpus sin terminador");
            }
        }
        return c;
    }

    private static int count(String line, String key) throws IOException {
        String[] f = line.split(" ");
        if (f.length != 2 || !f[0].equals(key)) {
            throw new IOException("se esperaba " + key);
        }
        return Integer.parseInt(f[1]);
    }
}
