#!/usr/bin/env python3
"""Etiquetas de la app de prueba de APP-5 (tests/reference/launcher-corpus).

Genera src/main/AndroidManifest.xml con una actividad de inicio por
etiqueta (activity-alias hacia Target). Las etiquetas cubren lo que separa
la búsqueda y el orden de Launcher3 de una comparación ingenua: palabras
con mayúsculas internas, siglas, cifras, signos, acentos compuestos y
descompuestos, ñ, ß, i turca, sigma final, alfabetos no latinos, CJK y
emoji. Deterministas: siempre las mismas y en el mismo orden.

Uso: python3 labels.py
"""

import os
from xml.sax.saxutils import quoteattr

FIXED = [
    "YouTube", "YouTube Music", "LEGO®Builder", "t-mobile", "T-Mobile", "Agar.io", "7-Eleven",
    "Dr. Web", "AT&T", "eBay", "iPhone Mover", "WhatsApp", "WhatsApp Business", "Signal",
    "Session", "Briar", "Tor Browser", "Orbot", "OsmAnd~", "F-Droid", "NewPipe", "K-9 Mail",
    "Aurora Store", "Molly", "Element", "Jami", "Conversations", "Neo Mambí", "neo mambí",
    "Ñandú", "Ñame", "Nadar", "Árbol", "Arbol", "Ábaco", "Abaco", "Écija", "Ecija", "Ülker",
    "Uber", "Straße", "Strasse", "STRASSE", "İstanbul", "Istanbul", "ıslak", "Işık", "Iğdır",
    "ΟΔΥΣΣΕΥΣ", "Οδυσσεύς", "σοφός", "Ελληνικά", "Ąžuolas", "Įvykis", "Ėglė", "Ūkis", "Lietuva",
    "Москва", "москва", "Ёлка", "Ежик", "Україна", "Їжак", "Ґанок", "العربية", "مرحبا", "شبكة",
    "עברית", "שלום", "ภาษาไทย", "สวัสดี", "हिन्दी", "नमस्ते", "বাংলা", "தமிழ்", "中文", "地图",
    "微信", "支付宝", "日本語", "ひらがな", "カタカナ", "한국어", "카카오톡", "네이버", "😀 Emoji",
    "👨‍👩‍👧 Familia", "🇨🇺 Cuba", "Café", "Café", "Cafè", "naïve", "naive", "Œuvre",
    "oeuvre", "Æble", "aeble", "Ørsted", "Ångström", "Zürich", "Zurich", "Señal", "Senal",
    "1Password", "2048", "100 Juegos", "3D Viewer", "A1", "a1", "A-1", "Ab", "aB", "AB", "ab",
    "...Puntos", "#Etiqueta", "@Arroba", "$Dinero", "€uro", "+Más", "(Paréntesis)", "[Corchete]",
    "_Subrayado", "-Guion", "¿Pregunta?", "¡Exclamación!", "«Comillas»", "“Inglesas”", " Espacio",
    "Espacio Doble  Dentro", "Tab\tDentro", "x", "X", "Ü", "ü", "ß", "Ǆemal", "ǅemal", "ǆemal",
    "ﬁnanzas", "fiNanzas", "Ⅻ Romanos", "½ Medio", "²Cuadrado", "١٢٣ أرقام", "Calculadora",
    "Calendario", "Cámara", "Contactos", "Configuración", "Ajustes", "Archivos", "Galería",
    "Mensajes", "Teléfono", "Reloj", "Mapas", "Música", "Notas", "Grabadora", "Linterna",
    "Brújula", "Radio FM", "Correo", "Navegador", "Tienda", "Juegos", "Fotos", "Vídeos",
]

# Nombres compuestos deterministas: palabras con y sin mayúsculas internas.
WORDS = ["mesh", "Chat", "TOR", "vpn", "Red", "señal", "Malla", "nodo", "Pasarela", "ÉXITO",
         "datos", "Mapa", "örbita", "Ñu", "Δέλτα", "Сеть", "网络", "شبكة", "Ping", "Bloque"]


def generated(n):
    out = []
    a, b = 7, 13
    for i in range(n):
        a = (a * 1103515245 + 12345) % 2**31
        b = (b * 69069 + 1) % 2**32
        w1 = WORDS[a % len(WORDS)]
        w2 = WORDS[b % len(WORDS)]
        sep = ["", " ", "-", ".", "_", "2"][(a >> 8) % 6]
        out.append(f"{w1}{sep}{w2}{'' if i % 3 else ' ' + str(i % 97)}")
    return out


def labels():
    seen = []
    for s in FIXED + generated(160):
        if s not in seen:
            seen.append(s)
    return seen


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    aliases = []
    for i, label in enumerate(labels()):
        # Un tabulador dentro del atributo lo normaliza el analizador de XML:
        # se escribe como referencia de carácter.
        attr = quoteattr(label).replace("\t", "&#9;")
        aliases.append(
            f'        <activity-alias\n'
            f'            android:name=".A{i:03d}"\n'
            f'            android:exported="true"\n'
            f'            android:label={attr}\n'
            f'            android:targetActivity=".Target">\n'
            f'            <intent-filter>\n'
            f'                <action android:name="android.intent.action.MAIN" />\n'
            f'                <category android:name="android.intent.category.LAUNCHER" />\n'
            f'            </intent-filter>\n'
            f'        </activity-alias>\n')
    manifest = (
        '<?xml version="1.0" encoding="utf-8"?>\n'
        '<!-- Generado por labels.py: no editar a mano. -->\n'
        '<manifest xmlns:android="http://schemas.android.com/apk/res/android">\n\n'
        '    <application android:label="Corpus del lanzador" android:allowBackup="false">\n'
        '        <activity android:name=".Target" android:exported="false" />\n'
        + "".join(aliases) +
        '    </application>\n'
        '</manifest>\n')
    path = os.path.join(here, "src", "main", "AndroidManifest.xml")
    with open(path, "w", encoding="utf-8") as f:
        f.write(manifest)
    print(f"{len(labels())} etiquetas → {path}")


if __name__ == "__main__":
    main()
