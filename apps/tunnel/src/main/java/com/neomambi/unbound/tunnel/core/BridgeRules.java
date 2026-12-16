package com.neomambi.unbound.tunnel.core;

import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_ADDRESS;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_ARGUMENT;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_CERT;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_EMPTY;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_FINGERPRINT;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_FORMAT;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_STUN;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_TOO_LONG;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_TOO_MANY;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_UNSUPPORTED;
import static com.neomambi.unbound.common.IUnboundTunnel.BRIDGE_URL;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/**
 * Puentes de Tor en Java: el oráculo de net/policy/src/bridges.rs, que explica
 * las reglas. Se usa a través de {@link ServiceRules}.
 */
final class BridgeRules {

    static final int MAX_BRIDGES = 64;
    static final int MAX_TEXT = 32 * 1024;
    static final int MAX_LINE = 2048;
    /** 52 octetos en base64 sin relleno. */
    private static final int CERT_CHARS = 70;
    private static final int MAX_STUN = 16;

    private static final List<String> UNSUPPORTED = Arrays.asList("meek", "meek_lite", "conjure", "dnstt",
            "obfs2", "obfs3", "scramblesuit", "fte");

    /** Argumentos de webtunnel, en el orden en que se guardan. */
    private static final List<String> WEB_KEYS = Arrays.asList("url", "addr", "cert", "cert-domain",
            "servername", "sni-imitation", "ver");
    /** Argumentos de snowflake, en el orden en que se guardan. */
    private static final List<String> SNOW_KEYS = Arrays.asList("fingerprint", "url", "ampcache", "fronts",
            "ice", "utls-imitate", "utls-nosni");
    private static final List<String> IMITATED = Arrays.asList("hellorandomizedalpn", "hellorandomizednoalpn",
            "hellofirefox_auto", "hellofirefox_55", "hellofirefox_56", "hellofirefox_63", "hellofirefox_65",
            "hellochrome_auto", "hellochrome_58", "hellochrome_62", "hellochrome_70", "hellochrome_72",
            "helloios_auto", "helloios_11_1", "helloios_12_1");

    private static final String BASE64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    private BridgeRules() {}

    /** Línea rechazada. */
    private static final class Bad extends Exception {
        final int reason;

        Bad(int reason) {
            super(null, null, false, false);
            this.reason = reason;
        }
    }

    static BridgeList parse(String text) {
        if (text.length() > MAX_TEXT) {
            return BridgeList.rejected(BRIDGE_TOO_LONG, 0);
        }
        List<String> out = new ArrayList<>();
        Set<String> seen = new HashSet<>();
        int start = 0;
        for (int number = 1; ; number++) {
            int end = start;
            while (end < text.length() && text.charAt(end) != '\n' && text.charAt(end) != '\r') {
                end++;
            }
            List<String> words = words(text, start, end);
            if (!words.isEmpty() && words.get(0).charAt(0) != '#') {
                if (end - start > MAX_LINE) {
                    return BridgeList.rejected(BRIDGE_TOO_LONG, number);
                }
                String bridge;
                try {
                    bridge = canonical(words);
                } catch (Bad e) {
                    return BridgeList.rejected(e.reason, number);
                }
                if (bridge.length() > MAX_LINE) {
                    return BridgeList.rejected(BRIDGE_TOO_LONG, number);
                }
                if (seen.add(identity(bridge))) {
                    if (out.size() == MAX_BRIDGES) {
                        return BridgeList.rejected(BRIDGE_TOO_MANY, number);
                    }
                    out.add(bridge);
                }
            }
            if (end == text.length()) {
                break;
            }
            boolean crlf = text.charAt(end) == '\r' && end + 1 < text.length() && text.charAt(end + 1) == '\n';
            start = end + (crlf ? 2 : 1);
        }
        return out.isEmpty() ? BridgeList.rejected(BRIDGE_EMPTY, 0) : BridgeList.accepted(out);
    }

    private static boolean separator(char c) {
        switch (c) {
            case ' ':
            case '\t':
            case 0x0b:
            case '\f':
            case 0xa0:
            case 0x200b:
            case 0x2060:
            case 0xfeff:
                return true;
            default:
                return false;
        }
    }

    private static List<String> words(String text, int start, int end) {
        List<String> words = new ArrayList<>();
        int from = -1;
        for (int i = start; i <= end; i++) {
            if (i == end || separator(text.charAt(i))) {
                if (from >= 0) {
                    words.add(text.substring(from, i));
                    from = -1;
                }
            } else if (from < 0) {
                from = i;
            }
        }
        return words;
    }

    private static String canonical(List<String> all) throws Bad {
        List<String> w = asciiEquals(all.get(0), "bridge") ? all.subList(1, all.size()) : all;
        if (w.isEmpty() || !ascii(w.get(0))) {
            throw new Bad(BRIDGE_FORMAT);
        }
        String first = w.get(0);
        if (endpoint(first)) {
            String fp = fingerprint(w, 1);
            if (w.size() > 2) {
                throw new Bad(BRIDGE_ARGUMENT);
            }
            return first + " " + fp;
        }
        if (UNSUPPORTED.contains(first.toLowerCase(Locale.ROOT))) {
            throw new Bad(BRIDGE_UNSUPPORTED);
        }
        boolean web = asciiEquals(first, "webtunnel");
        boolean snow = asciiEquals(first, "snowflake");
        if (!web && !snow && !asciiEquals(first, "obfs4")) {
            throw new Bad(BRIDGE_FORMAT);
        }
        if (w.size() < 2 || !endpoint(w.get(1))) {
            throw new Bad(BRIDGE_ADDRESS);
        }
        String fp = fingerprint(w, 2);
        if (web) {
            return "webtunnel " + w.get(1) + " " + fp + webtunnelArgs(w.subList(3, w.size()));
        }
        if (snow) {
            return "snowflake " + w.get(1) + " " + fp + snowflakeArgs(fp, w.subList(3, w.size()));
        }
        String cert = null;
        String iat = null;
        for (String arg : w.subList(3, w.size())) {
            int eq = arg.indexOf('=');
            if (eq < 0 || !ascii(arg)) {
                throw new Bad(BRIDGE_ARGUMENT);
            }
            String key = arg.substring(0, eq);
            String value = arg.substring(eq + 1);
            if (key.equals("cert") && cert == null) {
                cert = certificate(value);
            } else if (key.equals("iat-mode") && iat == null
                    && (value.equals("0") || value.equals("1") || value.equals("2"))) {
                iat = value;
            } else {
                throw new Bad(BRIDGE_ARGUMENT);
            }
        }
        if (cert == null) {
            throw new Bad(BRIDGE_CERT);
        }
        return "obfs4 " + w.get(1) + " " + fp + " cert=" + cert + " iat-mode=" + (iat == null ? "0" : iat);
    }

    /** Cómo se guarda el valor de un argumento, o por qué no vale. */
    private interface Check {
        String value(String key, String value) throws Bad;
    }

    private static String[] arguments(List<String> args, List<String> keys, Check check) throws Bad {
        String[] values = new String[keys.size()];
        for (String arg : args) {
            int eq = arg.indexOf('=');
            int i = eq < 0 || !ascii(arg) ? -1 : keys.indexOf(arg.substring(0, eq));
            if (i < 0 || values[i] != null) {
                throw new Bad(BRIDGE_ARGUMENT);
            }
            values[i] = check.value(keys.get(i), arg.substring(eq + 1));
        }
        return values;
    }

    private static String join(List<String> keys, String[] values) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < values.length; i++) {
            if (values[i] != null) {
                sb.append(' ').append(keys.get(i)).append('=').append(values[i]);
            }
        }
        return sb.toString();
    }

    private static String webtunnelArgs(List<String> args) throws Bad {
        String[] values = arguments(args, WEB_KEYS, BridgeRules::webtunnelValue);
        if (values[0] == null) {
            throw new Bad(BRIDGE_URL);
        }
        return join(WEB_KEYS, values);
    }

    private static String snowflakeArgs(String fp, List<String> args) throws Bad {
        String[] values = arguments(args, SNOW_KEYS, (key, v) -> snowflakeValue(fp, key, v));
        if (values[1] == null) {
            throw new Bad(BRIDGE_URL);
        }
        if (values[4] == null) {
            throw new Bad(BRIDGE_STUN);
        }
        if (values[2] != null && values[3] == null) {
            throw new Bad(BRIDGE_ARGUMENT);
        }
        values[0] = fp;
        return join(SNOW_KEYS, values);
    }

    private static String snowflakeValue(String fp, String key, String v) throws Bad {
        String low = v.toLowerCase(Locale.ROOT);
        int reason = BRIDGE_ARGUMENT;
        boolean ok;
        switch (key) {
            case "fingerprint":
                if (!asciiEquals(v, fp)) {
                    throw new Bad(BRIDGE_FINGERPRINT);
                }
                return fp;
            case "url":
            case "ampcache":
                return url(v);
            case "fronts":
                ok = true;
                for (String name : low.split(",", -1)) {
                    ok &= host(name);
                }
                break;
            case "ice":
                String[] servers = low.split(",", -1);
                reason = BRIDGE_STUN;
                ok = servers.length <= MAX_STUN;
                for (String server : servers) {
                    ok &= stun(server);
                }
                break;
            case "utls-imitate":
                ok = IMITATED.contains(low);
                break;
            default:
                ok = low.equals("true");
        }
        if (!ok) {
            throw new Bad(reason);
        }
        return low;
    }

    /** {@code stun:servidor[:puerto]}. */
    private static boolean stun(String entry) {
        if (!entry.startsWith("stun:")) {
            return false;
        }
        String server = entry.substring("stun:".length());
        int colon = server.indexOf(':');
        String host = colon < 0 ? server : server.substring(0, colon);
        return endpoint(server)
                || (colon < 0 || port(server.substring(colon + 1))) && (host(host) || ipv4(host));
    }

    private static String webtunnelValue(String key, String v) throws Bad {
        switch (key) {
            case "url":
                return url(v);
            case "addr":
                if (!endpoint(v)) {
                    throw new Bad(BRIDGE_ADDRESS);
                }
                return v;
            case "cert":
                if (v.length() != 44 || v.charAt(43) != '=' || !only(v.substring(0, 43), BASE64)) {
                    throw new Bad(BRIDGE_CERT);
                }
                return v;
            case "ver":
                if (v.isEmpty() || v.length() > 32 || !only(v, BASE64.substring(0, 62) + ".-+")) {
                    throw new Bad(BRIDGE_ARGUMENT);
                }
                return v;
            default:
                // cert-domain lleva un nombre; los otros dos, una lista.
                for (String name : key.equals("cert-domain") ? new String[] {v} : v.split(",", -1)) {
                    if (!host(name)) {
                        throw new Bad(BRIDGE_ARGUMENT);
                    }
                }
                return v;
        }
    }

    private static String url(String v) throws Bad {
        String scheme = "https://";
        if (v.length() < scheme.length() || !asciiEquals(v.substring(0, scheme.length()), scheme)) {
            throw new Bad(BRIDGE_URL);
        }
        int slash = v.indexOf('/', scheme.length());
        String authority = slash < 0 ? v.substring(scheme.length()) : v.substring(scheme.length(), slash);
        String path = slash < 0 ? "" : v.substring(slash);
        int colon = authority.indexOf(':');
        String host = colon < 0 ? authority : authority.substring(0, colon);
        boolean ok = (colon < 0 || port(authority.substring(colon + 1))) && (host(host) || ipv4(host));
        for (int i = 0; ok && i < path.length(); i++) {
            char c = path.charAt(i);
            ok = c == '%' ? i + 2 < path.length() && hex(path.charAt(i + 1)) && hex(path.charAt(i + 2))
                    : (BASE64 + "-._~!$&'()*,;=:@").indexOf(c) >= 0;
        }
        if (!ok) {
            throw new Bad(BRIDGE_URL);
        }
        return scheme + authority.toLowerCase(Locale.ROOT) + path;
    }

    /** Nombre de DNS con punto y cuya última etiqueta empieza por letra. */
    private static boolean host(String name) {
        String[] labels = name.split("\\.", -1);
        if (name.length() > 253 || labels.length < 2) {
            return false;
        }
        for (String l : labels) {
            if (l.isEmpty() || l.length() > 63 || l.startsWith("-") || l.endsWith("-")
                    || !only(l, BASE64.substring(0, 62) + "-")) {
                return false;
            }
        }
        return !digit(labels[labels.length - 1].charAt(0));
    }

    private static boolean only(String s, String allowed) {
        for (int i = 0; i < s.length(); i++) {
            if (allowed.indexOf(s.charAt(i)) < 0) {
                return false;
            }
        }
        return true;
    }

    private static String fingerprint(List<String> words, int i) throws Bad {
        if (words.size() <= i || words.get(i).length() != 40) {
            throw new Bad(BRIDGE_FINGERPRINT);
        }
        String fp = words.get(i);
        for (int k = 0; k < fp.length(); k++) {
            if (!hex(fp.charAt(k))) {
                throw new Bad(BRIDGE_FINGERPRINT);
            }
        }
        return fp.toUpperCase(Locale.ROOT);
    }

    private static String certificate(String value) throws Bad {
        String v = value.endsWith("==") ? value.substring(0, value.length() - 2)
                : value.endsWith("=") ? value.substring(0, value.length() - 1) : value;
        if (v.length() != CERT_CHARS) {
            throw new Bad(BRIDGE_CERT);
        }
        for (int i = 0; i < v.length(); i++) {
            char c = v.charAt(i);
            boolean letter = c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z';
            if (!letter && !digit(c) && c != '+' && c != '/') {
                throw new Bad(BRIDGE_CERT);
            }
        }
        return v;
    }

    private static String identity(String line) {
        String[] w = line.split(" ");
        boolean transport = Arrays.asList("obfs4", "webtunnel", "snowflake").contains(w[0]);
        return (transport ? w[0] + " " + w[1] + " " + w[2] : w[0] + " " + w[1]).toLowerCase(Locale.ROOT);
    }

    /** {@code IPv4:puerto} o {@code [IPv6]:puerto}, como lo lee la biblioteca estándar de Rust. */
    private static boolean endpoint(String s) {
        int colon = s.lastIndexOf(':');
        if (colon < 0 || !port(s.substring(colon + 1))) {
            return false;
        }
        String host = s.substring(0, colon);
        return host.startsWith("[") && host.endsWith("]") && host.length() >= 2
                ? ipv6(host.substring(1, host.length() - 1)) : ipv4(host);
    }

    private static boolean port(String p) {
        if (p.isEmpty() || p.length() > 5 || p.charAt(0) == '0') {
            return false;
        }
        int n = 0;
        for (int i = 0; i < p.length(); i++) {
            if (!digit(p.charAt(i))) {
                return false;
            }
            n = n * 10 + p.charAt(i) - '0';
        }
        return n <= 65535;
    }

    private static boolean ipv4(String h) {
        String[] parts = h.split("\\.", -1);
        if (parts.length != 4) {
            return false;
        }
        for (String p : parts) {
            if (p.isEmpty() || p.length() > 3 || p.length() > 1 && p.charAt(0) == '0') {
                return false;
            }
            int n = 0;
            for (int i = 0; i < p.length(); i++) {
                if (!digit(p.charAt(i))) {
                    return false;
                }
                n = n * 10 + p.charAt(i) - '0';
            }
            if (n > 255) {
                return false;
            }
        }
        return true;
    }

    private static boolean ipv6(String h) {
        int gap = h.indexOf("::");
        if (gap < 0) {
            return groups(h, true) == 8;
        }
        String head = h.substring(0, gap);
        String tail = h.substring(gap + 2);
        int a = head.isEmpty() ? 0 : groups(head, false);
        int b = tail.isEmpty() ? 0 : groups(tail, true);
        // «::» tiene que valer por un grupo al menos.
        return a >= 0 && b >= 0 && a + b <= 7;
    }

    /** Grupos de 16 bits de una parte sin {@code ::}, o -1; IPv4 al final vale por dos. */
    private static int groups(String s, boolean last) {
        String[] parts = s.split(":", -1);
        int n = 0;
        for (int i = 0; i < parts.length; i++) {
            String p = parts[i];
            if (last && i == parts.length - 1 && p.indexOf('.') >= 0) {
                if (!ipv4(p)) {
                    return -1;
                }
                n += 2;
                continue;
            }
            if (p.isEmpty() || p.length() > 4) {
                return -1;
            }
            for (int k = 0; k < p.length(); k++) {
                if (!hex(p.charAt(k))) {
                    return -1;
                }
            }
            n++;
        }
        return n;
    }

    private static boolean digit(char c) {
        return c >= '0' && c <= '9';
    }

    private static boolean hex(char c) {
        return digit(c) || c >= 'a' && c <= 'f' || c >= 'A' && c <= 'F';
    }

    private static boolean ascii(String s) {
        for (int i = 0; i < s.length(); i++) {
            if (s.charAt(i) > 0x7f) {
                return false;
            }
        }
        return true;
    }

    /** Igualdad sin mayúsculas solo en ASCII (la de Java también iguala «ſ» y «s»). */
    private static boolean asciiEquals(String s, String word) {
        return ascii(s) && s.equalsIgnoreCase(word);
    }

    // ----------------------------------------------------------------- plan

    static int[] plan(boolean readable, int remembered, boolean own, int bundle) {
        int action;
        if (!readable) {
            action = remembered == ServiceRuleSet.REMEMBERED_DIRECT
                    ? ServiceRuleSet.PLAN_DIRECT : ServiceRuleSet.PLAN_LOCKED;
        } else if (own) {
            action = ServiceRuleSet.PLAN_OWN;
        } else if (bundle == ServiceRuleSet.BUNDLE_WITH) {
            action = ServiceRuleSet.PLAN_BUNDLE;
        } else if (bundle == ServiceRuleSet.BUNDLE_STALE && remembered != ServiceRuleSet.REMEMBERED_DIRECT) {
            action = ServiceRuleSet.PLAN_EXPIRED;
        } else if (remembered == ServiceRuleSet.REMEMBERED_BRIDGES) {
            action = ServiceRuleSet.PLAN_LOST;
        } else {
            action = ServiceRuleSet.PLAN_DIRECT;
        }
        int remember = remembered;
        if (action == ServiceRuleSet.PLAN_DIRECT) {
            remember = ServiceRuleSet.REMEMBERED_DIRECT;
        } else if (action == ServiceRuleSet.PLAN_OWN || action == ServiceRuleSet.PLAN_BUNDLE) {
            remember = ServiceRuleSet.REMEMBERED_BRIDGES;
        }
        return new int[] {action, remember};
    }

    static String planCause(int action) {
        switch (action) {
            case ServiceRuleSet.PLAN_LOCKED:
                return "bridges-locked";
            case ServiceRuleSet.PLAN_EXPIRED:
                return "bridges-expired";
            case ServiceRuleSet.PLAN_LOST:
                return "bridges-lost";
            default:
                return null;
        }
    }
}
