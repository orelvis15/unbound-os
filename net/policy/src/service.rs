//! Reglas de los servicios Android del túnel, portadas de
//! `apps/tunnel/.../core/ServiceRules.java` (el oráculo) con paridad exacta.
//!
//! Los servicios Java quedan como adaptadores de la plataforma: leen lo que
//! solo Android sabe (UID del llamante, firma, consentimiento VPN, memoria,
//! propiedades) y aplican lo que se decide aquí. Lo que decide es esto:
//!
//! - quién puede usar la API de control ([`caller_verdict`]);
//! - el permiso de un solo uso para cambiar de modo ([`ModeGate`]) y el
//!   resultado del cambio ([`mode_change`]);
//! - los resultados de importar un catálogo y los modos configurados;
//! - cuándo el vigía rearranca el túnel ([`restart_delay`]);
//! - las direcciones internas de la interfaz ([`tun_addresses`]);
//! - las restricciones que impone como propietario del dispositivo, el
//!   perfil de poca memoria, las difusiones de arranque que atiende, el DNS
//!   privado por defecto y qué clave WireGuard se usa.
//!
//! Las funciones que en Java consultan a la plataforma a mitad de la
//! decisión reciben esa consulta como cierre o como entorno, y la llaman en
//! el mismo punto y el mismo número de veces que Java.

use std::collections::VecDeque;

use crate::jlang::eq_str;

/// `IUnboundTunnel.RESULT_OK`.
pub const RESULT_OK: i32 = 0;
/// `IUnboundTunnel.RESULT_NEEDS_CONSENT`.
pub const RESULT_NEEDS_CONSENT: i32 = 1;
/// `IUnboundTunnel.RESULT_NOT_CONFIGURED`.
pub const RESULT_NOT_CONFIGURED: i32 = 2;
/// `IUnboundTunnel.RESULT_BAD_SIGNATURE`.
pub const RESULT_BAD_SIGNATURE: i32 = 3;
/// `IUnboundTunnel.RESULT_EXPIRED`.
pub const RESULT_EXPIRED: i32 = 4;
/// `IUnboundTunnel.RESULT_INVALID`.
pub const RESULT_INVALID: i32 = 5;
/// `IUnboundTunnel.RESULT_DENIED`.
pub const RESULT_DENIED: i32 = 6;

/// `IUnboundTunnel.MODE_BLOCK`.
pub const MODE_BLOCK: i32 = 0;
/// `IUnboundTunnel.MODE_TOR`.
pub const MODE_TOR: i32 = 1;
/// `IUnboundTunnel.MODE_VPN`.
pub const MODE_VPN: i32 = 2;
/// `IUnboundTunnel.MODE_LOCAL`.
pub const MODE_LOCAL: i32 = 3;

// ---------------------------------------------------------------------------
// Llamantes de la API de control.

/// El llamante puede usar la API.
pub const CALLER_OK: i32 = 0;
/// El llamante es de otro usuario o perfil de Android.
pub const CALLER_OTHER_USER: i32 = 1;
/// El llamante no comparte la firma de este paquete.
pub const CALLER_BAD_SIGNATURE: i32 = 2;

/// UID por usuario de Android (`UserHandle.PER_USER_RANGE`).
pub const PER_USER_RANGE: i32 = 100_000;

/// ¿Puede `caller_uid` usar la API de control del túnel que corre como
/// `my_uid`? El propio proceso siempre; si no, tiene que ser del mismo
/// usuario de Android y compartir firma. `same_signature` (la consulta al
/// gestor de paquetes) solo se llama si las dos primeras reglas no deciden.
pub fn caller_verdict<E>(
    caller_uid: i32,
    my_uid: i32,
    same_signature: impl FnOnce() -> Result<bool, E>,
) -> Result<i32, E> {
    if caller_uid == my_uid {
        return Ok(CALLER_OK);
    }
    // División entera de Java: trunca hacia cero, como `/` en Rust.
    if caller_uid / PER_USER_RANGE != my_uid / PER_USER_RANGE {
        return Ok(CALLER_OTHER_USER);
    }
    Ok(if same_signature()? {
        CALLER_OK
    } else {
        CALLER_BAD_SIGNATURE
    })
}

// ---------------------------------------------------------------------------
// Cambio de modo.

/// Vigencia del permiso de cambio de modo: dos minutos.
pub const NONCE_TTL_MS: i64 = 120_000;

/// Permiso de un solo uso para cambiar de modo (§4): la pantalla pide uno
/// tras la confirmación de la persona y lo gasta en `setMode`. Solo hay uno
/// vivo a la vez, caduca a los [`NONCE_TTL_MS`] y se gasta también al
/// fallar.
///
/// Los tiempos son de un reloj monótono (`SystemClock.elapsedRealtime`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModeGate {
    /// Permiso vivo; 0 = ninguno.
    pub nonce: i64,
    /// Instante en que caduca.
    pub expires: i64,
}

impl ModeGate {
    /// Emite un permiso nuevo, distinto de 0, que sustituye al anterior.
    /// Si `random` falla, el estado no cambia.
    pub fn issue<E>(
        &mut self,
        now: i64,
        mut random: impl FnMut() -> Result<i64, E>,
    ) -> Result<i64, E> {
        loop {
            let n = random()?;
            if n != 0 {
                self.nonce = n;
                self.expires = now.wrapping_add(NONCE_TTL_MS);
                return Ok(n);
            }
        }
    }

    /// ¿Es `candidate` el permiso vivo y sin caducar? Lo gasta siempre.
    pub fn consume(&mut self, candidate: i64, now: i64) -> bool {
        let valid = candidate != 0 && candidate == self.nonce && now < self.expires;
        self.nonce = 0;
        valid
    }
}

/// Lo que el cambio de modo consulta o hace en Android.
pub trait ModeEnv {
    /// Error del entorno (una excepción de Java), que corta la decisión.
    type Error;
    /// Falta el consentimiento VPN de Android (`VpnService.prepare != null`).
    fn needs_consent(&mut self) -> Result<bool, Self::Error>;
    /// Hay un catálogo WireGuard vigente.
    fn vpn_configured(&mut self) -> Result<bool, Self::Error>;
    /// Aplica el modo: al servicio en marcha o guardado para su arranque.
    fn apply(&mut self, mode: i32) -> Result<(), Self::Error>;
}

/// Resultado de `setMode` con el permiso ya comprobado. Sin permiso válido
/// se deniega; con un modo desconocido o sin consentimiento VPN no se
/// aplica nada. El modo VPN sin catálogo se guarda pero el túnel sigue
/// bloqueado (§5), y se avisa con [`RESULT_NOT_CONFIGURED`].
pub fn mode_change<E: ModeEnv>(nonce_valid: bool, mode: i32, env: &mut E) -> Result<i32, E::Error> {
    if !nonce_valid {
        return Ok(RESULT_DENIED);
    }
    if !matches!(mode, MODE_BLOCK | MODE_TOR | MODE_VPN | MODE_LOCAL) {
        return Ok(RESULT_INVALID);
    }
    if env.needs_consent()? {
        return Ok(RESULT_NEEDS_CONSENT);
    }
    let configured = mode != MODE_VPN || env.vpn_configured()?;
    env.apply(mode)?;
    Ok(if configured {
        RESULT_OK
    } else {
        RESULT_NOT_CONFIGURED
    })
}

// ---------------------------------------------------------------------------
// Catálogo.

/// Sin error al verificar el catálogo.
pub const IMPORT_NO_ERROR: i32 = -1;
/// `ConfigBundle.Error.INVALID.ordinal()`.
pub const IMPORT_INVALID: i32 = 0;
/// `ConfigBundle.Error.UNKNOWN_KEY.ordinal()`.
pub const IMPORT_UNKNOWN_KEY: i32 = 1;
/// `ConfigBundle.Error.BAD_SIGNATURE.ordinal()`.
pub const IMPORT_BAD_SIGNATURE: i32 = 2;
/// `ConfigBundle.Error.EXPIRED.ordinal()`.
pub const IMPORT_EXPIRED: i32 = 3;
/// `ConfigBundle.Error.NOT_YET_VALID.ordinal()`.
pub const IMPORT_NOT_YET_VALID: i32 = 4;

/// Resultado de `importConfig` para el error de verificación `error`
/// ([`IMPORT_NO_ERROR`] si el catálogo es válido y quedó guardado).
pub fn import_result(error: i32) -> i32 {
    match error {
        IMPORT_NO_ERROR => RESULT_OK,
        IMPORT_BAD_SIGNATURE | IMPORT_UNKNOWN_KEY => RESULT_BAD_SIGNATURE,
        IMPORT_EXPIRED | IMPORT_NOT_YET_VALID => RESULT_EXPIRED,
        _ => RESULT_INVALID,
    }
}

/// Máscara de `getConfiguredModes`: Tor siempre; VPN si hay catálogo vigente.
pub fn configured_modes(vpn_configured: bool) -> i32 {
    let mut modes = 1 << MODE_TOR;
    if vpn_configured {
        modes |= 1 << MODE_VPN;
    }
    modes
}

/// Causa del estado bloqueado cuando el servicio del túnel no corre.
pub fn stopped_cause(has_consent: bool) -> &'static str {
    if has_consent {
        "servicio detenido"
    } else {
        "sin consentimiento VPN"
    }
}

// ---------------------------------------------------------------------------
// Vigía.

/// Rearranques inmediatos permitidos dentro de [`RESTART_WINDOW_MS`].
pub const RESTART_BURST: usize = 3;
/// Ventana en la que se cuentan los rearranques.
pub const RESTART_WINDOW_MS: i64 = 60_000;
/// Espera de un rearranque cuando ya hubo [`RESTART_BURST`] en la ventana.
pub const RESTART_BACKOFF_MS: i64 = 30_000;

/// Espera antes de rearrancar el túnel muerto en `now`. Los tres primeros
/// rearranques de un minuto son inmediatos; los siguientes esperan 30 s,
/// para no entrar en un bucle si el túnel muere al arrancar. `recent` son
/// los instantes de los rearranques anteriores (el de este se añade).
pub fn restart_delay(recent: &mut VecDeque<i64>, now: i64) -> i64 {
    while let Some(&first) = recent.front() {
        if now.wrapping_sub(first) >= RESTART_WINDOW_MS {
            recent.pop_front();
        } else {
            break;
        }
    }
    let delay = if recent.len() < RESTART_BURST {
        0
    } else {
        RESTART_BACKOFF_MS
    };
    recent.push_back(now.wrapping_add(delay));
    delay
}

// ---------------------------------------------------------------------------
// Direcciones internas.

/// Octetos al azar que necesita [`tun_addresses`].
pub const TUN_SEED_BYTES: usize = 7;

/// Direcciones de la interfaz del túnel (`TunAddresses`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunAddresses {
    /// Dirección IPv4 de la interfaz (`.2`).
    pub ipv4: String,
    /// Dirección IPv6 de la interfaz (`::2`).
    pub ipv6: String,
    /// Resolvedor virtual IPv4 (`.53`).
    pub dns_v4: String,
    /// Resolvedor virtual IPv6 (`::53`).
    pub dns_v6: String,
}

/// Las direcciones que salen de `seed`: un prefijo ULA `fdXX:XXXX:XXXX::/48`
/// (RFC 4193) y una red `10.A.B.0/24` con `A` entre 16 y 254, para no chocar
/// con 10.0.0.0/12 (emulador y muchos routers). `None` si `seed` no tiene
/// [`TUN_SEED_BYTES`] octetos.
pub fn tun_addresses(seed: &[u8]) -> Option<TunAddresses> {
    if seed.len() != TUN_SEED_BYTES {
        return None;
    }
    let u = |i: usize| u32::from(seed[i]);
    // Grupos de 16 bits en hexadecimal sin ceros a la izquierda (RFC 5952),
    // como Integer.toHexString.
    let prefix = format!(
        "{:x}:{:x}:{:x}::",
        0xfd00 | u(0),
        u(1) << 8 | u(2),
        u(3) << 8 | u(4)
    );
    let net = format!("10.{}.{}.", 16 + u(5) % 239, u(6));
    Some(TunAddresses {
        ipv4: format!("{net}2"),
        ipv6: format!("{prefix}2"),
        dns_v4: format!("{net}53"),
        dns_v6: format!("{prefix}53"),
    })
}

// ---------------------------------------------------------------------------
// Bloqueo, perfil, arranque, DNS privado y claves.

/// `UserManager.DISALLOW_CONFIG_VPN`.
pub const DISALLOW_CONFIG_VPN: &str = "no_config_vpn";
/// `UserManager.DISALLOW_CONFIG_TETHERING`.
pub const DISALLOW_CONFIG_TETHERING: &str = "no_config_tethering";
/// `UserManager.DISALLOW_ADD_USER`.
pub const DISALLOW_ADD_USER: &str = "no_add_user";
/// `UserManager.DISALLOW_ADD_MANAGED_PROFILE`.
pub const DISALLOW_ADD_MANAGED_PROFILE: &str = "no_add_managed_profile";
/// `UserManager.DISALLOW_ADD_CLONE_PROFILE` (oculta en el SDK; AOSP 14+).
pub const DISALLOW_ADD_CLONE_PROFILE: &str = "no_add_clone_profile";
/// `UserManager.DISALLOW_ADD_PRIVATE_PROFILE` (Android 15+).
pub const DISALLOW_ADD_PRIVATE_PROFILE: &str = "no_add_private_profile";

/// Restricciones de usuario que el túnel impone como propietario del
/// dispositivo en Android `sdk`: nadie cambia la VPN ni comparte la
/// conexión, y no se crean usuarios ni perfiles sin túnel (NET-06).
pub fn owner_restrictions(sdk: i32) -> Vec<&'static str> {
    let mut r = vec![
        DISALLOW_CONFIG_VPN,
        DISALLOW_CONFIG_TETHERING,
        DISALLOW_ADD_USER,
        DISALLOW_ADD_MANAGED_PROFILE,
    ];
    if sdk >= 34 {
        r.push(DISALLOW_ADD_CLONE_PROFILE);
    }
    if sdk >= 35 {
        r.push(DISALLOW_ADD_PRIVATE_PROFILE);
    }
    r
}

/// Memoria a partir de la cual el teléfono no es de gama baja: 3 GiB.
pub const LOW_MEMORY_BYTES: i64 = 3 * 1024 * 1024 * 1024;

/// ¿Perfil de poca memoria (docs/DISPOSITIVOS.md)? Si la ROM lo fija
/// (`ro.unbound.profile=lite`), si Android lo declara (Android Go,
/// `ro.config.low_ram`) o con 3 GiB de RAM o menos. Sin `ActivityManager`
/// (`has_activity_manager` falso) solo cuenta la propiedad.
pub fn low_memory(
    profile: Option<&[u16]>,
    has_activity_manager: bool,
    low_ram_device: bool,
    total_mem: i64,
) -> bool {
    if profile.is_some_and(|p| eq_str(p, "lite")) {
        return true;
    }
    if !has_activity_manager {
        return false;
    }
    if low_ram_device {
        return true;
    }
    total_mem > 0 && total_mem <= LOW_MEMORY_BYTES
}

/// `Intent.ACTION_LOCKED_BOOT_COMPLETED`.
pub const ACTION_LOCKED_BOOT_COMPLETED: &str = "android.intent.action.LOCKED_BOOT_COMPLETED";
/// `Intent.ACTION_BOOT_COMPLETED`.
pub const ACTION_BOOT_COMPLETED: &str = "android.intent.action.BOOT_COMPLETED";
/// `Intent.ACTION_MY_PACKAGE_REPLACED`.
pub const ACTION_MY_PACKAGE_REPLACED: &str = "android.intent.action.MY_PACKAGE_REPLACED";

/// ¿Es una de las difusiones protegidas del arranque que atiende el túnel?
/// Solo el sistema puede enviarlas; cualquier otra se ignora (R-05).
pub fn is_system_boot(action: Option<&[u16]>) -> bool {
    action.is_some_and(|a| {
        eq_str(a, ACTION_LOCKED_BOOT_COMPLETED)
            || eq_str(a, ACTION_BOOT_COMPLETED)
            || eq_str(a, ACTION_MY_PACKAGE_REPLACED)
    })
}

/// `ConnectivitySettingsManager.PRIVATE_DNS_MODE_OFF_STRING`.
pub const PRIVATE_DNS_OFF: &str = "off";
/// Primera versión de Android con DNS privado (9, API 28).
pub const PRIVATE_DNS_FIRST_SDK: i32 = 28;

/// Valor de `private_dns_default_mode` que hay que escribir, o `None` si no
/// hay nada que hacer (§2: sin DNS sobre TLS automático del sistema).
pub fn private_dns_wanted(sdk: i32, current: Option<&[u16]>) -> Option<&'static str> {
    if sdk < PRIVATE_DNS_FIRST_SDK {
        return None;
    }
    if current.is_some_and(|c| eq_str(c, PRIVATE_DNS_OFF)) {
        None
    } else {
        Some(PRIVATE_DNS_OFF)
    }
}

/// ¿Se usa la clave WireGuard del paquete en lugar de la del equipo? Solo
/// en las compilaciones de laboratorio y si el paquete trae una.
pub fn use_lab_key(debug_build: bool, has_lab_key: bool) -> bool {
    debug_build && has_lab_key
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jlang::utf16;

    #[test]
    fn caller_rules_and_signature_only_when_needed() {
        let never = || -> Result<bool, ()> { panic!("no debía consultar la firma") };
        assert_eq!(caller_verdict(10_123, 10_123, never), Ok(CALLER_OK));
        assert_eq!(
            caller_verdict(1_010_123, 10_200, never),
            Ok(CALLER_OTHER_USER)
        );
        assert_eq!(
            caller_verdict(10_200, 10_123, || Ok::<_, ()>(true)),
            Ok(CALLER_OK)
        );
        assert_eq!(
            caller_verdict(10_200, 10_123, || Ok::<_, ()>(false)),
            Ok(CALLER_BAD_SIGNATURE)
        );
        assert_eq!(
            caller_verdict(10_200, 10_123, || Err::<bool, _>("x")),
            Err("x")
        );
        // Truncado hacia cero, como Java: -1 y 1 están en el «usuario 0».
        assert_eq!(caller_verdict(-1, 1, || Ok::<_, ()>(true)), Ok(CALLER_OK));
        assert_eq!(caller_verdict(i32::MIN, 0, never), Ok(CALLER_OTHER_USER));
    }

    #[test]
    fn nonce_is_single_use_nonzero_and_expires() {
        let mut g = ModeGate::default();
        let mut seq = [0i64, 0, 42].into_iter();
        assert_eq!(g.issue(1_000, || Ok::<_, ()>(seq.next().unwrap())), Ok(42));
        assert_eq!(g.expires, 121_000);
        assert!(!g.consume(41, 2_000));
        // El intento fallido también lo gasta.
        assert!(!g.consume(42, 2_000));
        g.issue(1_000, || Ok::<_, ()>(7)).unwrap();
        assert!(!g.consume(7, 121_000));
        g.issue(1_000, || Ok::<_, ()>(7)).unwrap();
        assert!(g.consume(7, 120_999));
        assert!(!g.consume(0, 0));
        let before = g;
        assert_eq!(g.issue(5, || Err::<i64, _>("rng")), Err("rng"));
        assert_eq!(g, before);
        let mut late = ModeGate::default();
        late.issue(i64::MAX, || Ok::<_, ()>(1)).unwrap();
        assert_eq!(late.expires, i64::MAX.wrapping_add(NONCE_TTL_MS));
    }

    #[derive(Default)]
    struct Env {
        consent_missing: bool,
        configured: bool,
        calls: Vec<String>,
    }

    impl ModeEnv for Env {
        type Error = ();
        fn needs_consent(&mut self) -> Result<bool, ()> {
            self.calls.push("consent".into());
            Ok(self.consent_missing)
        }
        fn vpn_configured(&mut self) -> Result<bool, ()> {
            self.calls.push("configured".into());
            Ok(self.configured)
        }
        fn apply(&mut self, mode: i32) -> Result<(), ()> {
            self.calls.push(format!("apply {mode}"));
            Ok(())
        }
    }

    #[test]
    fn mode_change_order_and_results() {
        let mut e = Env::default();
        assert_eq!(mode_change(false, MODE_TOR, &mut e), Ok(RESULT_DENIED));
        assert_eq!(mode_change(true, 4, &mut e), Ok(RESULT_INVALID));
        assert_eq!(mode_change(true, -1, &mut e), Ok(RESULT_INVALID));
        assert!(e.calls.is_empty());
        e.consent_missing = true;
        assert_eq!(
            mode_change(true, MODE_TOR, &mut e),
            Ok(RESULT_NEEDS_CONSENT)
        );
        assert_eq!(e.calls, ["consent"]);
        e.consent_missing = false;
        e.calls.clear();
        assert_eq!(
            mode_change(true, MODE_VPN, &mut e),
            Ok(RESULT_NOT_CONFIGURED)
        );
        assert_eq!(e.calls, ["consent", "configured", "apply 2"]);
        e.calls.clear();
        assert_eq!(mode_change(true, MODE_LOCAL, &mut e), Ok(RESULT_OK));
        assert_eq!(e.calls, ["consent", "apply 3"]);
        e.configured = true;
        assert_eq!(mode_change(true, MODE_VPN, &mut e), Ok(RESULT_OK));
    }

    #[test]
    fn import_and_modes() {
        assert_eq!(import_result(IMPORT_NO_ERROR), RESULT_OK);
        assert_eq!(import_result(IMPORT_UNKNOWN_KEY), RESULT_BAD_SIGNATURE);
        assert_eq!(import_result(IMPORT_BAD_SIGNATURE), RESULT_BAD_SIGNATURE);
        assert_eq!(import_result(IMPORT_EXPIRED), RESULT_EXPIRED);
        assert_eq!(import_result(IMPORT_NOT_YET_VALID), RESULT_EXPIRED);
        assert_eq!(import_result(IMPORT_INVALID), RESULT_INVALID);
        assert_eq!(import_result(99), RESULT_INVALID);
        assert_eq!(configured_modes(false), 0b010);
        assert_eq!(configured_modes(true), 0b110);
        assert_eq!(stopped_cause(true), "servicio detenido");
        assert_eq!(stopped_cause(false), "sin consentimiento VPN");
    }

    #[test]
    fn restart_burst_then_backoff_and_window() {
        let mut r = VecDeque::new();
        assert_eq!(restart_delay(&mut r, 1_000), 0);
        assert_eq!(restart_delay(&mut r, 5_000), 0);
        assert_eq!(restart_delay(&mut r, 9_000), 0);
        assert_eq!(restart_delay(&mut r, 12_000), RESTART_BACKOFF_MS);
        assert_eq!(r.back(), Some(&42_000));
        let mut r = VecDeque::new();
        for t in [0, 1_000, 2_000] {
            restart_delay(&mut r, t);
        }
        assert_eq!(restart_delay(&mut r, 62_000), 0);
    }

    #[test]
    fn addresses_from_seed() {
        let a = tun_addresses(&[0x75, 0x6e, 0x62, 0x6f, 0x75, 95, 0]).unwrap();
        assert_eq!(a.ipv4, "10.111.0.2");
        assert_eq!(a.ipv6, "fd75:6e62:6f75::2");
        assert_eq!(a.dns_v4, "10.111.0.53");
        assert_eq!(a.dns_v6, "fd75:6e62:6f75::53");
        let z = tun_addresses(&[0; 7]).unwrap();
        assert_eq!(z.ipv6, "fd00:0:0::2");
        assert_eq!(z.ipv4, "10.16.0.2");
        let m = tun_addresses(&[0xff; 7]).unwrap();
        assert_eq!(m.ipv4, "10.32.255.2");
        assert_eq!(m.ipv6, "fdff:ffff:ffff::2");
        assert!(tun_addresses(&[0; 6]).is_none());
        assert!(tun_addresses(&[0; 8]).is_none());
    }

    #[test]
    fn restrictions_by_version() {
        assert_eq!(owner_restrictions(26).len(), 4);
        assert!(!owner_restrictions(33).contains(&DISALLOW_ADD_CLONE_PROFILE));
        assert!(owner_restrictions(34).contains(&DISALLOW_ADD_CLONE_PROFILE));
        assert!(!owner_restrictions(34).contains(&DISALLOW_ADD_PRIVATE_PROFILE));
        assert_eq!(owner_restrictions(35).len(), 6);
    }

    #[test]
    fn profile_boot_dns_and_keys() {
        let lite = utf16("lite");
        assert!(low_memory(Some(&lite), false, false, 0));
        assert!(!low_memory(Some(&utf16("LITE")), true, false, 8 << 30));
        assert!(!low_memory(None, false, true, 1));
        assert!(low_memory(None, true, true, 8 << 30));
        assert!(low_memory(None, true, false, LOW_MEMORY_BYTES));
        assert!(!low_memory(None, true, false, LOW_MEMORY_BYTES + 1));
        assert!(!low_memory(None, true, false, 0));

        assert!(is_system_boot(Some(&utf16(ACTION_BOOT_COMPLETED))));
        assert!(is_system_boot(Some(&utf16(ACTION_LOCKED_BOOT_COMPLETED))));
        assert!(is_system_boot(Some(&utf16(ACTION_MY_PACKAGE_REPLACED))));
        assert!(!is_system_boot(Some(&utf16(
            "android.intent.action.boot_completed"
        ))));
        assert!(!is_system_boot(None));

        assert_eq!(private_dns_wanted(27, None), None);
        assert_eq!(private_dns_wanted(28, None), Some("off"));
        assert_eq!(
            private_dns_wanted(35, Some(&utf16("opportunistic"))),
            Some("off")
        );
        assert_eq!(private_dns_wanted(35, Some(&utf16("off"))), None);

        assert!(use_lab_key(true, true));
        assert!(!use_lab_key(false, true));
        assert!(!use_lab_key(true, false));
    }
}
