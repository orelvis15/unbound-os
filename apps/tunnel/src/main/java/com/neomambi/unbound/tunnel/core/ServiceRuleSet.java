package com.neomambi.unbound.tunnel.core;

import java.util.List;
import java.util.function.BooleanSupplier;
import java.util.function.LongSupplier;

/**
 * Reglas de los servicios Android del túnel: quién usa la API de control,
 * el permiso de cambio de modo, los resultados de la API, el vigía, las
 * direcciones internas, las restricciones como propietario, el perfil de
 * poca memoria, las difusiones de arranque, el DNS privado por defecto y la
 * clave WireGuard. Los servicios solo leen lo que sabe Android y aplican lo
 * que se decide aquí.
 *
 * <p>Dos implementaciones con el mismo comportamiento: {@link ServiceRules}
 * (Java, el oráculo) y {@link NativeServiceRules} (Rust,
 * net/policy/src/service.rs). {@link Core#rules()} elige.
 */
public interface ServiceRuleSet {

    /** {@link #callerVerdict}: puede usar la API. */
    int CALLER_OK = 0;
    /** {@link #callerVerdict}: es de otro usuario o perfil. */
    int CALLER_OTHER_USER = 1;
    /** {@link #callerVerdict}: no comparte la firma. */
    int CALLER_BAD_SIGNATURE = 2;

    /**
     * ¿Puede {@code callerUid} usar la API del túnel que corre como
     * {@code myUid}? {@code sameSignature} solo se consulta si hace falta.
     */
    int callerVerdict(int callerUid, int myUid, BooleanSupplier sameSignature);

    /**
     * Emite un permiso de cambio de modo (distinto de 0, válido dos minutos)
     * que sustituye al anterior. {@code gate} es el estado: {nonce, caduca}.
     */
    long gateIssue(long[] gate, long now, LongSupplier random);

    /** ¿Es {@code candidate} el permiso vivo? Lo gasta siempre. */
    boolean gateConsume(long[] gate, long candidate, long now);

    /** Resultado de {@code setMode} con el permiso ya comprobado. */
    int modeChange(boolean nonceValid, int mode, ModeEnv env);

    /** Resultado de {@code importConfig}; {@code error} null si quedó importado. */
    int importResult(ConfigBundle.Error error);

    /** Máscara de {@code getConfiguredModes}. */
    int configuredModes(boolean vpnConfigured);

    /** Causa del bloqueo cuando el servicio del túnel no corre. */
    String stoppedCause(boolean hasConsent);

    /**
     * Espera antes de que el vigía rearranque el túnel muerto en {@code now},
     * con los rearranques anteriores en {@code recent}. Devuelve
     * {espera, rearranques que hay que recordar…}.
     */
    long[] restartDelay(long[] recent, long now);

    /** Direcciones internas que salen de {@code seed} ({@link TunAddresses#SEED_BYTES} octetos). */
    TunAddresses tunAddresses(byte[] seed);

    /** Restricciones de usuario que impone el propietario del dispositivo en Android {@code sdk}. */
    List<String> ownerRestrictions(int sdk);

    /** ¿Perfil de poca memoria? */
    boolean lowMemory(String profile, boolean hasActivityManager, boolean lowRamDevice, long totalMem);

    /** ¿Es una de las difusiones protegidas del arranque? */
    boolean isSystemBoot(String action);

    /** Valor de {@code private_dns_default_mode} que hay que escribir, o null. */
    String privateDnsWanted(int sdk, String current);

    /** ¿Se usa la clave WireGuard del paquete en lugar de la del equipo? */
    boolean useLabKey(boolean debugBuild, boolean hasLabKey);

    /** Lo que el cambio de modo consulta o hace en Android. */
    interface ModeEnv {
        /** Falta el consentimiento VPN ({@code VpnService.prepare != null}). */
        boolean needsConsent();

        /** Hay un catálogo WireGuard vigente. */
        boolean vpnConfigured();

        /** Aplica el modo al servicio en marcha, o lo guarda y lo arranca. */
        void apply(int mode);
    }
}
