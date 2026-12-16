package com.neomambi.unbound.tunnel;

import android.content.Context;
import android.content.SharedPreferences;
import android.os.UserManager;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;

import java.nio.ByteBuffer;
import java.security.KeyStore;
import java.security.SecureRandom;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Secretos del usuario (clave WireGuard del equipo, catálogo importado y puentes de Tor) en
 * almacenamiento cifrado por credenciales, envueltos con una clave AES-GCM de
 * Android Keystore. No están disponibles antes del primer desbloqueo: en ese
 * intervalo el modo VPN permanece bloqueado.
 */
final class SecretStore {

    private static final String FILE = "secrets";
    private static final String ALIAS = "unbound_tunnel_wrap";
    private static final int IV_LEN = 12;

    private final Context context;

    SecretStore(Context context) {
        this.context = context.getApplicationContext();
    }

    boolean available() {
        return context.getSystemService(UserManager.class).isUserUnlocked();
    }

    /** Hay un valor guardado, aunque no se pueda descifrar. */
    boolean has(String name) {
        return available() && prefs().contains(name);
    }

    byte[] get(String name) {
        if (!available()) {
            return null;
        }
        String b64 = prefs().getString(name, null);
        if (b64 == null) {
            return null;
        }
        try {
            byte[] blob = Base64.decode(b64, Base64.NO_WRAP);
            ByteBuffer buf = ByteBuffer.wrap(blob);
            byte[] iv = new byte[IV_LEN];
            buf.get(iv);
            byte[] ct = new byte[buf.remaining()];
            buf.get(ct);
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.DECRYPT_MODE, key(), new GCMParameterSpec(128, iv));
            c.updateAAD(name.getBytes(java.nio.charset.StandardCharsets.UTF_8));
            return c.doFinal(ct);
        } catch (Exception e) {
            return null;
        }
    }

    boolean put(String name, byte[] value) {
        if (!available()) {
            return false;
        }
        try {
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.ENCRYPT_MODE, key());
            c.updateAAD(name.getBytes(java.nio.charset.StandardCharsets.UTF_8));
            byte[] ct = c.doFinal(value);
            byte[] iv = c.getIV();
            ByteBuffer buf = ByteBuffer.allocate(iv.length + ct.length);
            buf.put(iv).put(ct);
            return prefs().edit().putString(name, Base64.encodeToString(buf.array(), Base64.NO_WRAP)).commit();
        } catch (Exception e) {
            return false;
        }
    }

    void remove(String name) {
        if (available()) {
            prefs().edit().remove(name).commit();
        }
    }

    private SharedPreferences prefs() {
        return context.getSharedPreferences(FILE, Context.MODE_PRIVATE);
    }

    private SecretKey key() throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        KeyStore.Entry entry = ks.getEntry(ALIAS, null);
        if (entry instanceof KeyStore.SecretKeyEntry) {
            return ((KeyStore.SecretKeyEntry) entry).getSecretKey();
        }
        KeyGenerator gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        gen.init(new KeyGenParameterSpec.Builder(ALIAS,
                KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setRandomizedEncryptionRequired(true)
                .build(), new SecureRandom());
        return gen.generateKey();
    }
}
