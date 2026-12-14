#!/usr/bin/env python3
# Copyright 2026 The Unbound OS Authors
# SPDX-License-Identifier: Apache-2.0
"""Genera el corpus determinista del oráculo de Launcher3.

Uso: python3 -I gen_corpus.py SALIDA [SEMILLA]

El corpus tiene nombres de app (etiquetas), consultas y registros de apps
(etiqueta, componente, usuario y estado del perfil). Todas las cadenas se
escriben como unidades UTF-16 en hexadecimal (4 dígitos por unidad, "-" si
está vacía), para poder llevar sustitutos sueltos. El generador usa su propio
PRNG (splitmix64) para no depender de la versión de Python, y no usa
unicodedata: las descomposiciones se escriben a mano.

Formato:
    L3CORPUS 1
    labels N      + N líneas
    queries M     + M líneas
    apps K        + K líneas "etiqueta paquete clase serie propio tipo desbloq. silencio"
    end
"""

import sys

MASK = (1 << 64) - 1


class Rng:
    """splitmix64."""

    def __init__(self, seed):
        self.s = seed & MASK

    def next(self):
        self.s = (self.s + 0x9E3779B97F4A7C15) & MASK
        z = self.s
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK
        return z ^ (z >> 31)

    def below(self, n):
        return self.next() % n

    def chance(self, num, den):
        return self.below(den) < num

    def pick(self, seq):
        return seq[self.below(len(seq))]


# ---------------------------------------------------------------- utilidades

def units(s):
    """Unidades UTF-16 de s. Los sustitutos sueltos se escriben con \\ud83d
    en el código y Python los guarda como puntos de código sueltos."""
    out = []
    for ch in s:
        cp = ord(ch)
        if cp >= 0x10000:
            cp -= 0x10000
            out.append(0xD800 + (cp >> 10))
            out.append(0xDC00 + (cp & 0x3FF))
        else:
            out.append(cp)
    return out


def hexs(u):
    return "".join("%04x" % x for x in u) if u else "-"


# Unidades UTF-16 de un sustituto suelto: chr(0xD83D) en Python.
def lone(cp):
    return chr(cp)


# ------------------------------------------------------------ material base

# Casos de StringMatcherUtilityTest y nombres de marca con mayúsculas, dígitos
# y símbolos.
FIXED_LABELS = [
    "white cow", "whiteCow", "whiteCOW", "whitecowCOW", "white2cow", "whitecow",
    "whitEcow", "whitecowCow", "whitecow cow", "whitecowcow", "whit ecowcow",
    "cats&dogs", "cats&Dogs", "2+43", "Q", "  Q", "elephant", "Elephant",
    "电子邮件", "Bot", "bot", "다운로드", "드라이브", "다운로드 드라이브", "운로 드라이브",
    "로드라이브", "abc", "Alpha", "", "DDz", "SNKRS", "flutterappflorafy", "LEGO®",
    "flutterappFlorafy", "MetroZone", "metroXZone", "GPay", "WhatsApp", "aaaA",
    "OtherLauncherTestApp", "Dǲ", "DDǅ", "ǅ DD", "Dwǲ", "wDwǲ", "ᾋwDwǲ", "ᾋᾋwDwǲ",
    "ᾋᾋwDwǲ®", "TestActivity13", "Test-Activity-12", "AA2", "AAA2", "ab2",
    "el3suhwee", "t-mobile", "t-Mobile", "t--Mobile", "tr--Mobile", "Agar.io",
    "Hole.Io", "\u00b5Torrent®", "LEGO®Builder", "LEGO®builder", "lego®builder",
    "HEAD BALL 2", "OFL Agent Application", "D D z", "Battery Stats",
    "System UWB Field Test",
    "YouTube", "YouTube Music", "YouTube Kids", "T-Mobile", "7-Eleven", "7-ELEVEN",
    "Play Store", "Google Play Store", "Gmail", "Google", "Maps", "Chrome",
    "eBay", "iHeartRadio", "McDonald's", "Disney+", "Prime Video", "HBO Max", "X",
    "Ⓧ", "PayPal", "Uber", "Uber Eats", "Lyft", "Spotify", "TikTok", "Snapchat",
    "Instagram", "Facebook", "Messenger", "LinkedIn", "Zoom", "Slack", "Discord",
    "Twitch", "Netflix", "Duolingo", "Waze", "Signal", "Telegram", "Threads",
    "Pokémon GO", "Poke\u0301mon GO", "Clash of Clans", "Candy Crush Saga", "Roblox",
    "Minecraft", "Among Us", "PUBG MOBILE", "Call of Duty®: Mobile", "FIFA 23",
    "eFootball™ 2024", "NBA 2K24", "2048", "1Password", "3DMark", "4shared",
    "9GAG", "24me", "123 Numbers", "Ab1Cd2", "A1", "a1b2c3", "ABC123def",
    "iPhone", "iOS", "macOS", "IKEA", "H&M", "AT&T", "Coca-Cola", "Wi-Fi",
    "e-Mail", "E-Mail", "Re:Kreators", "C++ Compiler", "C#", "F#", ".NET",
    "_underscore", "-dash", "(Paren)", "[Bracket]", "{Brace}", "«Guillemets»",
    "“Quoted”", "‘Single’", "'Apostrophe", "\"Quote", "#hashtag", "@mention",
    "$Money", "€uro", "¥en", "₹upee", "100%", "50/50", "1/2 Price", "½ Price",
    "x²", "E=mc²", "a+b", "a<b", "a~b", "a^b", "a`b", "a´b", "a|b", "Ⅻ Clock",
    "ⅻ", "① First", "Ⓐpp", "ⓐpp", "ªFirst", "ºSecond", "ʰModifier",
    "Settings", "Ajustes", "Configuración", "Cámara", "Música", "Teléfono",
    "Mensajes", "Contactos", "Galería", "Reloj", "Calculadora", "Calendario",
    "Archivos", "Señal", "Niñera", "Pingüino", "Ñandú", "ñu", "Ñu", "Nube",
    "Año Nuevo", "Mañana", "Canción", "Fútbol", "Búsqueda", "Corazón",
    "Über", "Straße", "STRASSE", "Strasse", "Fußball", "Größe", "Ärzte", "Öffi",
    "DB Navigator", "Einstellungen", "Spaß", "Maße", "Masse", "ẞ", "GROẞ",
    "İş Bankası", "Işık", "ışık", "ISIK", "isik", "İstanbul", "ISTANBUL",
    "istanbul", "Türk Telekom", "Yemeksepeti", "Şok", "Ödeme", "Çiçek", "Ğ",
    "DİYARBAKIR", "Iİıi", "İI", "I\u0307", "i\u0307", "İ\u0307", "I\u0307stanbul",
    "Ρυθ\u03bcίσεις", "ΟΔΟΣ", "ΣΟΦΟΣ", "Όσος", "ΟΔΥΣΣΕΥΣ", "ΣΊΣΥΦΟΣ", "Σ", "ΑΣ",
    "ΑΣ Β", "ΑΣ'Β", "ΑΣ.", "ΑΣ\u0301", "ΑΣΑ", "ªΣ", "ʰΣ", "ǅΣ", "ΑΣǅ",
    "ΑΣ😀", "😀ΑΣ", "ΑΣ\u0345", "ΣΑΣ Σ", "Σ\ud83d", "ς", "σ", "Μουσική",
    "Įrašai", "Ąžuolas", "Ėjimas", "Šešėlis", "Žinios", "Ūkis", "Ìr", "Í",
    "Ĩ", "Ì", "I\u0300", "J\u0301", "Į\u0301", "I\u0328\u0301", "JĮ",
    "I\u0303ra", "Yra", "yra", "Įėjimas",
    "Настройки", "Телефон", "ВКонтакте", "Яндекс Музыка", "Сбербанк Онлайн",
    "Ёлка", "ёлка", "Елка", "Ґанок", "Їжак", "Ђак", "Љубав", "Њива", "МТС",
    "Госуслуги", "Й", "И\u0306",
    "الإعدادات", "واتساب", "الهاتف", "رسائل", "القرآن الكريم", "ت\u064eش\u0652ك\u0650يل",
    "م\u064fح\u064eم\u064e\u0651د", "٠١٢٣", "كتاب", "ﻻ", "لا", "ی", "ي", "ک", "ك", "پ",
    "הגדרות", "טלפון", "וואטסאפ", "ש\u05b8\u05c1לו\u05b9ם", "ב\u05b0\u05bcר\u05b5אש\u05b4\u05c1ית", "עברית",
    "การต\u0e31\u0e49งค\u0e48า", "โทรศ\u0e31พท\u0e4c", "ไลน\u0e4c", "เกม", "แอป", "๑๒๓", "ภาษาไทย", "เเ",
    "स\u0947ट\u093f\u0902ग\u094dस", "\u095e\u094bन", "फ\u093c\u094bन", "य\u0942ट\u094dय\u0942ब", "ह\u093fन\u094dद\u0940", "१२३", "क\u094dषत\u094dर\u093fय",
    "设置", "微信", "支付宝", "淘宝", "抖音", "哔哩哔哩", "高德地图", "百度地图",
    "設定", "電話", "郵件", "中国银行", "京东", "美团", "拼多多", "小红书",
    "知乎", "今日头条", "饿了么", "网易云音乐", "QQ音乐", "腾讯视频", "𠀀", "〇",
    "々", "⺀", "電子郵件", "电子 邮件", "WeChat微信", "微信WeChat",
    "カメラ", "ゲーム", "メルカリ", "ぐるなび", "ポケモンGO", "楽天市場",
    "ＬＩＮＥ", "ﾗｲﾝ", "ひらがな", "カタカナ", "ヴ", "ゔ", "ー", "ゝ", "ヽ",
    "アプリ", "すし", "スシ", "ｽｼ", "ｶﾞ", "ガ", "か\u3099",
    "설정", "카카오톡", "네이버", "쿠팡", "배달의민족", "ㄷ", "ᄃ", "한글",
    "한", "한",
    "😀", "😀 Smile", "Fire🔥", "🔥Fire", "👨\u200d👩\u200d👧 Family", "🏳\ufe0f\u200d🌈 Pride",
    "❤\ufe0fLove", "❤Love", "🇪🇸 España", "👍🏽 Like", "1\ufe0f\u20e3 One", "©Copy", "™Mark",
    "⭐Star", "☀Sun", "✈\ufe0f Travel", "🎮Games", "📷Camera", "🧑\u200d💻 Dev",
    "👩🏽\u200d🚀", "😀😁", "a😀b", "😀a", "a😀",
    "\ud83d", "\ude00", "x\ud83d", "\ude00x", "\ud83d\ud83d", "\ude00\ud83d",
    "a\ud800b", "a\udfffb", "\ud83dApp", "App\ude00", "😀\ud83d",
    "\ude00\ude00", "A\ud83d", "\ud83dA",
    "Ä", "A\u0308", "Å", "A\u030a", "\u212b", "é", "e\u0301", "É", "E\u0301",
    "a\u0308\u0323", "a\u0323\u0308", "ä\u0323", "ạ\u0308", "ậ", "a\u0323\u0302",
    "a\u0302\u0323", "ấ", "o\u0302\u0303", "ỗ", "e\u0301\u0301", "e\u0300\u0301",
    "e\u0301\u0300", "n\u0303", "ñ", "Ñ", "N\u0303", "u\u0308", "ü", "ǖ",
    "u\u0308\u0304", "ü\u0304", "c\u0327", "ç", "s\u030c", "š", "ﬁle", "ﬀ",
    "file", "æ", "ae", "Æ", "œ", "oe", "ø", "ð", "þ", "ß", "ss", "SS",
    "K", "\u212a", "\u03a9", "\u2126", "\u00b5", "\u03bc", "Ａｐｐ", "ａｐｐ", "ＡＰＰ", "Ⓐ", "ⓐ", "ǈ",
    "ǋ", "ǲ", "ǅ", "ᾈ", "ᾀ", "𝐀𝐩𝐩", "𝐚", "𐐀pp", "𐐨pp", "𞤀", "𞤢",
    "A\u00a0B", "A\u2028B", "A\u2029B", "A\u3000B", "A\tB", "A\u200bB",
    "A\u200dB", "A\u200cB", "A\u00adB", "\ufeffApp", "A\u200fB", "A\u2009B",
    " Leading", "Trailing ", "Double  Space", " ", "  ", "a", "A", "1", "-",
    "®", ".", "ab", "aB", "Ab", "AB", "a ", " a", "a-", "-a", "1a", "a1",
    "\ufffd", "A\ufffdB", "\uffff", "A\uffffB", "\ufffe", "\ue000", "A\ue000",
    "\U000f0000", "\u0378", "A\u0378B", "\U00040000",
    # Cadenas de las pruebas de rust/apps/launcher/tests/l3_port.rs.
    "ΑΣ'Β😀", "ISPARTA İZMİR", "ISPARTA", "instagram", "æble", "Game 1", "Game 2",
    "Private notes", "Private", "J\u0303", "Maps", "maps",
    # Caracteres añadidos a Unicode después de 15.1 (ICU 75 los ve sin asignar).
    "\u1c89\u1c8a", "\ua7cb\ua7cc", "\U00010d50\U00010d70", "\u20c1 Riyal",
    "\U0001fae9 Face",
]

WORDS_LATIN = [
    "you", "tube", "play", "store", "maps", "mail", "drive", "photo", "camera",
    "music", "video", "chat", "news", "weather", "clock", "calendar", "notes",
    "files", "settings", "phone", "message", "contacts", "wallet", "bank", "shop",
    "food", "delivery", "fit", "health", "game", "puzzle", "racing", "battle",
    "cloud", "home", "smart", "light", "radio", "pod", "cast", "book", "reader",
    "scan", "translate", "keyboard", "launcher", "browser", "fox", "duck", "go",
    "pay", "cash", "ride", "taxi", "hotel", "trip", "flight", "train", "metro",
    "zone", "sky", "star", "fire", "ice", "dragon", "hero", "king", "craft",
    "world", "city", "farm", "candy", "crush", "clash", "legends", "league",
    "soccer", "ball", "head", "lego", "builder", "flutter", "agar", "hole",
    "eleven", "mobile", "signal", "gram", "snap", "tok", "face", "link", "drop",
    "box", "note", "keep", "task", "sync", "vpn", "secure", "guard", "auth",
    "key", "pass", "io", "app", "hub", "lab", "pro", "max", "lite", "plus",
    "ajustes", "cámara", "música", "teléfono", "mensajes", "galería", "reloj",
    "niño", "señal", "año", "mañana", "pingüino", "corazón", "canción", "fútbol",
    "información", "búsqueda", "descargas", "ñandú", "straße", "fußball",
    "größe", "ärzte", "öffi", "übersicht", "nachrichten", "bahn", "spaß",
    "weiß", "ışık", "istanbul", "iş", "bankası", "türk", "şok", "ödeme",
    "çiçek", "kırmızı", "ılık", "įrašai", "ąžuolas", "ėjimas", "šešėlis",
    "žinios", "ūkis", "yra", "café", "naïve", "résumé", "coöperate",
    "smörgåsbord", "crème", "brûlée", "façade", "jalapeño", "øre", "ærø",
    "łódź", "kraków", "čeština", "ľudia", "ő", "ű", "ţară", "ș", "ț", "đ", "ơ",
    "ư", "việt", "tiếng",
]

WORDS_OTHER = [
    "настройки", "телефон", "контакты", "музыка", "камера", "карты", "почта",
    "ёлка", "щука", "їжак", "ґанок", "ђак", "љубав",
    "ρυθ\u03bcίσεις", "\u03bcουσική", "κά\u03bcερα", "τηλέφωνο", "οδός", "σοφός", "ελλάς",
    "الإعدادات", "الهاتف", "رسائل", "كتاب", "م\u064fح\u064eم\u064e\u0651د", "ت\u064eش\u0652ك\u0650يل",
    "הגדרות", "טלפון", "ש\u05b8\u05c1לו\u05b9ם", "עברית",
    "การต\u0e31\u0e49งค\u0e48า", "โทรศ\u0e31พท\u0e4c", "เกม", "แอป", "ภาษาไทย",
    "स\u0947ट\u093f\u0902ग\u094dस", "फ\u093c\u094bन", "ह\u093fन\u094dद\u0940", "क\u094dषत\u094dर\u093fय", "स\u0902ग\u0940त",
    "设置", "微信", "支付宝", "地图", "音乐", "视频", "邮件", "电子", "银行", "天气",
    "設定", "電話", "郵件", "音樂", "天氣",
    "カメラ", "ゲーム", "アプリ", "ひらがな", "すし", "ポケモン", "楽天",
    "설정", "카카오톡", "네이버", "드라이브", "다운로드", "음악", "날씨",
    "😀", "🔥", "👨\u200d👩\u200d👧", "❤\ufe0f", "🇪🇸", "👍🏽", "⭐", "🎮", "📷",
]

SEPARATORS = ["", "", "", " ", " ", " ", "-", ".", "_", "&", "+", "®", "™", ":",
              "'", "/", " - ", "  ", "·", "!", "\u00a0", "–", "—", "•", "|"]

SUFFIXES = ["2", "3", "13", "7", "24", "2024", "Pro", "HD", "Go", "Lite", "X",
            "٣", "३", "๓", "３", "①", "Ⅳ", "²", "½", "+", "®", "™", "!", "?",
            "😀", "🔥", "\ud83d", "\U0001f3fd"]

PREFIXES = ["7-", "1", "24", "my", "i", "e", "the ", "el ", "la ", "der ",
            "📷", "🎮", "«", "(", "#", "@", "$", "¡", "¿", " ", "\ud83d"]

# Letras con su descomposición (escrita a mano, NFD).
DECOMP = {
    "á": "a\u0301", "é": "e\u0301", "í": "i\u0301", "ó": "o\u0301",
    "ú": "u\u0301", "ñ": "n\u0303", "ü": "u\u0308", "ä": "a\u0308",
    "ö": "o\u0308", "å": "a\u030a", "ç": "c\u0327", "ş": "s\u0327",
    "ğ": "g\u0306", "š": "s\u030c", "ž": "z\u030c", "č": "c\u030c",
    "ą": "a\u0328", "ę": "e\u0328", "ė": "e\u0307", "į": "i\u0328",
    "ū": "u\u0304", "ő": "o\u030b", "ű": "u\u030b", "ê": "e\u0302",
    "ô": "o\u0302", "â": "a\u0302", "è": "e\u0300", "à": "a\u0300",
    "ï": "i\u0308", "ë": "e\u0308", "ř": "r\u030c", "ý": "y\u0301",
    "Á": "A\u0301", "É": "E\u0301", "Ñ": "N\u0303", "Ü": "U\u0308",
    "Ä": "A\u0308", "Ö": "O\u0308", "Ç": "C\u0327", "Ş": "S\u0327",
    "İ": "I\u0307", "Š": "S\u030c", "Ž": "Z\u030c", "Ą": "A\u0328",
    "Į": "I\u0328", "Ė": "E\u0307", "Ū": "U\u0304", "ế": "e\u0302\u0301",
    "ạ": "a\u0323", "ệ": "e\u0323\u0302", "ơ": "o\u031b", "ư": "u\u031b",
    "ё": "е\u0308", "й": "и\u0306", "ї": "і\u0308",
    "ά": "α\u0301", "έ": "ε\u0301", "ί": "ι\u0301",
    "ό": "ο\u0301", "ύ": "υ\u0301", "ή": "η\u0301",
    "ώ": "ω\u0301", "ガ": "カ\u3099", "ポ": "ホ\u309a", "ゔ": "う\u3099",
}
COMBINING = ["\u0300", "\u0301", "\u0302", "\u0303", "\u0308", "\u030a",
             "\u0323", "\u0327", "\u0328", "\u0331", "\u0345", "\u0307",
             "\u031b", "\u0330", "\u20dd", "\ufe0f", "\u200d", "\u034f"]


def restyle(rng, word):
    k = rng.below(8)
    if k == 0:
        return word.upper()
    if k in (1, 2):
        return word[:1].upper() + word[1:]
    if k == 3:
        return "".join(c.upper() if rng.chance(1, 3) else c for c in word)
    if k == 4:
        return word.lower()
    return word


def accentize(rng, s):
    """Descompone letras, añade marcas sueltas o desordena marcas."""
    out = []
    for ch in s:
        if ch in DECOMP and rng.chance(1, 3):
            d = DECOMP[ch]
            if len(d) >= 3 and rng.chance(1, 2):
                # Marcas fuera del orden canónico (no FCD).
                d = d[0] + d[:0:-1]
            out.append(d)
        else:
            out.append(ch)
        if ch.isalpha() and rng.chance(1, 40):
            out.append(rng.pick(COMBINING))
    return "".join(out)


def turkish(rng, s):
    m = {"i": "ı", "I": "İ", "ı": "i", "İ": "I"}
    return "".join(m[c] if c in m and rng.chance(1, 2) else c for c in s)


def make_label(rng):
    nwords = 1 + rng.below(3)
    words = []
    for _ in range(nwords):
        pool = WORDS_LATIN if rng.chance(7, 10) else WORDS_OTHER
        words.append(restyle(rng, rng.pick(pool)))
    sep = rng.pick(SEPARATORS)
    if rng.chance(1, 3):
        # camelCase / PascalCase sin separador.
        words = [w[:1].upper() + w[1:] if i or rng.chance(1, 2) else w
                 for i, w in enumerate(words)]
        sep = ""
    s = sep.join(words)
    if rng.chance(1, 4):
        s = s + rng.pick(["", " ", "-", ""]) + rng.pick(SUFFIXES)
    if rng.chance(1, 8):
        s = rng.pick(PREFIXES) + s
    if rng.chance(1, 4):
        s = accentize(rng, s)
    if rng.chance(1, 10):
        s = turkish(rng, s)
    if rng.chance(1, 12):
        s = s.upper()
    return s


def cut(rng, s, start, length):
    u = units(s)
    piece = u[start:start + length]
    return "".join(chr(x) for x in piece)


def utf16_join(u):
    """Cadena de Python a partir de unidades UTF-16 (pares recompuestos)."""
    out = []
    i = 0
    while i < len(u):
        c = u[i]
        if 0xD800 <= c <= 0xDBFF and i + 1 < len(u) and 0xDC00 <= u[i + 1] <= 0xDFFF:
            out.append(chr(0x10000 + ((c - 0xD800) << 10) + (u[i + 1] - 0xDC00)))
            i += 2
        else:
            out.append(chr(c))
            i += 1
    return "".join(out)


def word_starts(u):
    starts = [0]
    for i in range(1, len(u)):
        a, b = u[i - 1], u[i]
        if a == 0x20 or (0x61 <= a <= 0x7A and 0x41 <= b <= 0x5A) or chr(a) in "-._&+®:'/":
            starts.append(i)
    return starts


FIXED_QUERIES = [
    "white", "white ", "white c", "cow", "dog", "&", "43", "3", "q", "e", "eL",
    "电", "电子", "子", "邮件", "ba", "phant", "elephants", "다", "드", "ㄷ",
    "åbç", "ål", "ㄷㄷ", "åç", "you", "tube", "out", "mobile", "io", "eleven",
    "7", "11", "lego", "builder", "", " ", "  ", "a", "A", "1", "-", "®", ".",
    "ı", "i", "I", "İ", "i\u0307", "is", "ış", "işık", "ISIK", "istanbul",
    "σ", "ς", "Σ", "οδος", "ΟΔΟΣ", "σοφ", "ß", "ss", "SS", "strasse", "straße",
    "gross", "groß", "ae", "æ", "oe", "œ", "fi", "ﬁ", "file", "k", "\u212a", "ω",
    "\u00b5", "\u03bc", "ａｐｐ", "app", "ﾗｲﾝ", "ライン", "らいん", "line", "ｶﾞ", "が",
    "か", "が\u3099", "ゔ", "ヴ", "すし", "スシ", "한", "ㅎ", "ᄒ", "하",
    "한", "ë", "e\u0308", "é", "e\u0301", "e", "ñ", "n", "n\u0303",
    "ü", "u", "ä", "a\u0308", "ạ", "a\u0323\u0308", "a\u0308\u0323", "ậ",
    "ч", "ё", "е", "й", "и", "ї", "ﻻ", "لا", "ی", "ي", "ک", "ك", "٣", "३",
    "๓", "３", "①", "ⅳ", "Ⅳ", "½", "²", "😀", "🔥", "\ud83d", "\ude00",
    "😀", "😁", "👨", "👨\u200d", "👨\u200d👩", "❤", "❤\ufe0f", "🇪", "🇪🇸", "👍",
    "\ufffd", "\uffff", "\ufffe", "\ue000", "\U000f0000", "\u0378",
    "\U00040000", "a\uffff", "a\ufffd", "x\ud83d", "\ude00x", "\ud83d\ud83d",
    "电子邮件啊", "QQ音乐", "q音", "音乐", "微信", "微", "wechat微", "郵件",
    "設", "设", "地图", "图", "〇", "々", "⺀", "𠀀", "中国", "银行",
    "сбер", "телефон", "Телефон", "ТЕЛ", "яндекс", "музыка",
    "ال", "الهاتف", "هاتف", "تشكيل", "שלום", "טלפון", "การ", "เกม", "แอป",
    "स\u0947ट", "\u095e\u094bन", "फ\u093c\u094b", "क\u094dष", "ąž", "aż", "į", "i\u0307\u0301", "ì",
    "i\u0307\u0300", "yra", "ir", "y", "j\u0307\u0301", "Ì", "ǆ", "ǅ",
    "dž", "ǉ", "lj", "ᾀ", "ᾈ", "𐐨", "𐐀", "𝐚", "𞤢", "𞤀", "a\u00a0b",
    "\u00a0", "\u3000", "\t", "\u200b", "\u200d", "\u00ad", "\ufeff", "a\u00adb",
    "a\u200bb", "settings", "ajustes", "config", "cámara", "camara", "música",
    "musica", "teléfono", "telefono", "senal", "señal", "pinguino", "pingüino",
    "uber", "über", "ubersicht", "fussball", "fußball", "arzte", "ärzte",
    "turk", "türk", "sok", "şok", "odeme", "ödeme", "cicek", "çiçek",
    "\u1c8a", "\ua7cc", "\U00010d70", "\u20c1",
    "INSTA", "İNSTA", "insta", "信we", "信WE", "信", "GAME", "priv", "smile",
    "\u0130", "I\u0307", "\u00e6", "n", "Ñ",
]


def make_queries(rng, labels):
    qs = list(FIXED_QUERIES)
    nonempty = [l for l in labels if l]
    while len(qs) < 2200:
        lab = rng.pick(nonempty)
        u = units(lab)
        k = rng.below(20)
        if k < 8:
            # Prefijo desde un inicio de palabra.
            st = rng.pick(word_starts(u))
            q = utf16_join(u[st:st + 1 + rng.below(6)])
        elif k < 11:
            # Subcadena cualquiera (puede cortar pares sustitutos).
            st = rng.below(len(u))
            q = utf16_join(u[st:st + 1 + rng.below(5)])
        elif k < 13:
            q = lab
        elif k < 14:
            q = lab + rng.pick(["s", "x", " ", "😀", "\u0301"])
        elif k < 16:
            st = rng.pick(word_starts(u))
            q = accentize(rng, utf16_join(u[st:st + 2 + rng.below(4)]))
        elif k < 17:
            q = turkish(rng, utf16_join(u[: 1 + rng.below(6)]))
        elif k < 18:
            q = rng.pick(WORDS_OTHER)[: 1 + rng.below(3)]
        else:
            q = rng.pick(WORDS_LATIN)[: 1 + rng.below(5)]
        t = rng.below(6)
        if t == 0:
            q = q.upper()
        elif t == 1:
            q = q.lower()
        qs.append(q)
    return qs


def main():
    out = sys.argv[1]
    seed = int(sys.argv[2], 0) if len(sys.argv) > 2 else 0x1A3C0DE
    rng = Rng(seed)

    labels = list(FIXED_LABELS)
    seen = set(labels)
    while len(labels) < 2200:
        s = make_label(rng)
        if s not in seen:
            seen.add(s)
            labels.append(s)
    queries = make_queries(rng, labels)

    # Apps: una por etiqueta, más repeticiones de nombre con otro componente,
    # clases distintas del mismo paquete y clones en otros perfiles.
    apps = []

    def add(li, pkg, cls, serial, own, kind, unlocked, quiet):
        apps.append((li, pkg, cls, serial, own, kind, unlocked, quiet))

    for i in range(len(labels)):
        pkg = "com.l3.app%04d" % rng.below(10000)
        if rng.chance(1, 10):
            pkg = rng.pick(["com.L3.App", "com.l3.app", "org.l3", "a", "Z.z"]) + str(i)
        cls = pkg + rng.pick([".MainActivity", ".Main", ".ui.Launcher", ".Ünicode",
                              ".Activity_" + str(i), ".中文"])
        add(i, pkg, cls, 0, True, "m", True, False)
    n = len(labels)
    for k in range(150):
        li = rng.below(n)
        add(li, "com.dup.p%03d" % k, "com.dup.Main", 0, True, "m", True, False)
    for k in range(100):
        li = rng.below(n)
        base = apps[li]
        add(li, base[1], base[2] + "Alias" + str(k), 0, True, "m", True, False)
    states = [(True, False), (True, True), (False, False), (False, True)]
    for k in range(240):
        li = rng.below(n)
        base = apps[li]
        kind = rng.pick(["w", "w", "p", "c"])
        serial = {"w": 10, "p": 11, "c": 12}[kind]
        if kind == "w" and rng.chance(1, 4):
            serial = 150
        unlocked, quiet = rng.pick(states)
        add(li, base[1], base[2], serial, False, kind, unlocked, quiet)
    # Entrada del espacio privado.
    li = labels.index("Settings")
    add(li, "com.android.privatespace", "com.android.privatespace.Entry", 0, True, "m",
        True, False)
    # Quitar duplicados exactos de (componente, usuario).
    uniq = []
    keys = set()
    for a in apps:
        key = (a[1], a[2], a[3])
        if key not in keys:
            keys.add(key)
            uniq.append(a)
    apps = uniq

    with open(out, "w", encoding="ascii", newline="\n") as f:
        f.write("L3CORPUS 1\n")
        f.write("labels %d\n" % len(labels))
        for s in labels:
            f.write(hexs(units(s)) + "\n")
        f.write("queries %d\n" % len(queries))
        for s in queries:
            f.write(hexs(units(s)) + "\n")
        f.write("apps %d\n" % len(apps))
        for (li, pkg, cls, serial, own, kind, unlocked, quiet) in apps:
            f.write("%d %s %s %d %d %s %d %d\n" % (
                li, hexs(units(pkg)), hexs(units(cls)), serial, int(own), kind,
                int(unlocked), int(quiet)))
        f.write("end\n")
    print("labels %d queries %d apps %d" % (len(labels), len(queries), len(apps)))


if __name__ == "__main__":
    main()
