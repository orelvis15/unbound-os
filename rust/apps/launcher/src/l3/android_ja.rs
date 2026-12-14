//! Reordenación de escrituras del japonés tal como la trae Android.
//!
//! AOSP modifica un único archivo de datos de intercalación de ICU,
//! `external/icu/icu4c/source/data/coll/ja.txt` (igual en android15-release y
//! en main): en la personalización `private-kana`, que importan las
//! intercalaciones `standard` y `unihan` del japonés, cambia
//! `[reorder Latn Kana Hani]` (CLDR) por `[reorder Kana Hani]`. En Android, por
//! tanto, el japonés ordena kana, después Han y después latín (y el resto de
//! escrituras), mientras que CLDR e ICU4X ponen el latín delante. El emulador
//! lo confirma: `getReorderCodes()` de `ja`/`ja-JP` devuelve `[22, 17]`
//! (Kana, Hani). El resto de archivos de `coll/` de AOSP es idéntico a ICU 75.1.
//!
//! ICU4X no admite cambiar los códigos de reordenación en tiempo de ejecución,
//! así que se envuelven sus datos compilados en un proveedor que, solo para el
//! japonés, sustituye la tabla de reordenación de bytes iniciales de los pesos
//! primarios (`CollationReorderingV1`) por la que ICU construye para
//! `[reorder Kana Hani]`
//! (`CollationData::makeReorderRanges` de ICU4C). El resto de datos (raíz,
//! personalización kana y orden JIS de los Han) es el de ICU4X.

use icu_collator::options::CollatorOptions;
use icu_collator::provider::{
    Baked, CollationDiacriticsV1, CollationJamoV1, CollationMetadataV1, CollationReordering,
    CollationReorderingV1, CollationRootV1, CollationSpecialPrimariesV1, CollationTailoringV1,
};
use icu_collator::{Collator, CollatorPreferences};
use icu_locale_core::subtags::language;
use icu_normalizer::provider::{
    Baked as NormalizerBaked, NormalizerNfdDataV1, NormalizerNfdTablesV1,
};
use icu_provider::prelude::*;
use zerovec::ZeroVec;

use super::Error;

/// Primer byte inicial que se puede reordenar: los grupos especiales
/// (espacios, puntuación, símbolos, monedas, dígitos) ocupan los anteriores.
/// 0x28 y 0x29 son el hueco que la raíz reserva delante del latín.
const FIRST_REORDERABLE: u8 = 0x28;
/// Bytes iniciales del latín en la raíz de ICU4X (CLDR 49).
const LATIN: (u8, u8) = (0x2A, 0x5E);
/// Byte inicial de hiragana y katakana.
const KANA: (u8, u8) = (0x7D, 0x7D);
/// Bytes iniciales de Han: desde `[last regular]`, donde la personalización
/// japonesa coloca los ideogramas JIS, hasta los pesos implícitos.
const HAN: (u8, u8) = (0x82, 0xFD);
/// Resto de escrituras (griego, cirílico, …), en orden de la raíz.
const OTHERS: (u8, u8) = (0x61, 0x81);

/// `Collator` para el japonés con la reordenación de Android.
pub(crate) fn new_collator(
    prefs: CollatorPreferences,
    options: CollatorOptions,
) -> Result<Collator, Error> {
    Collator::try_new_unstable(&AndroidJaProvider, prefs, options)
        .map_err(|e| Error::Data(e.to_string()))
}

/// `true` si `language` usa los datos japoneses de intercalación.
pub(crate) fn applies(language: &str) -> bool {
    language == "ja"
}

/// Bytes de `group` en orden, saltando los de `except`.
fn bytes(group: (u8, u8), except: Option<(u8, u8)>) -> impl Iterator<Item = u8> {
    (group.0..=group.1).filter(move |b| except.is_none_or(|(lo, hi)| !(lo..=hi).contains(b)))
}

/// Tabla que asigna, a partir de `start`, bytes iniciales consecutivos a los
/// grupos en el orden dado (lo que hace `addLowScriptRange` de ICU4C).
fn assign(groups: &[(u8, u8)], start: u8) -> [Option<u8>; 256] {
    let mut table = [None; 256];
    let mut next = start;
    for &group in groups {
        let except = (group == OTHERS).then_some(KANA);
        for b in bytes(group, except) {
            table[usize::from(b)] = Some(next);
            next = next.wrapping_add(1);
        }
    }
    table
}

/// Tabla de `[reorder Kana Hani]` construida sobre la de ICU4X para
/// `[reorder Latn Kana Hani]`, o `None` si esta no tiene la disposición de
/// bytes esperada (otra versión de los datos): entonces se deja la de CLDR.
fn android_table(cldr: &[u8]) -> Option<Vec<u8>> {
    if cldr.len() != 256 {
        return None;
    }
    // ICU4C, con el latín primero, no mueve el hueco reservado delante de él.
    let expected = assign(&[LATIN, KANA, HAN, OTHERS], LATIN.0);
    let matches_cldr = expected
        .iter()
        .zip(cldr)
        .all(|(e, &c)| e.is_none_or(|e| e == c));
    if !matches_cldr {
        return None;
    }
    let android = assign(&[KANA, HAN, LATIN, OTHERS], FIRST_REORDERABLE);
    Some(
        cldr.iter()
            .zip(android.iter())
            .map(|(&c, a)| a.unwrap_or(c))
            .collect(),
    )
}

/// Datos compilados de ICU4X con la reordenación japonesa de Android.
struct AndroidJaProvider;

macro_rules! delegate {
    ($provider:ty, $baked:expr, $($marker:ty),+) => {
        $(
            impl DataProvider<$marker> for $provider {
                fn load(&self, req: DataRequest) -> Result<DataResponse<$marker>, DataError> {
                    DataProvider::<$marker>::load(&$baked, req)
                }
            }
        )+
    };
}

delegate!(
    AndroidJaProvider,
    Baked,
    CollationRootV1,
    CollationTailoringV1,
    CollationDiacriticsV1,
    CollationJamoV1,
    CollationMetadataV1,
    CollationSpecialPrimariesV1
);
delegate!(
    AndroidJaProvider,
    NormalizerBaked,
    NormalizerNfdDataV1,
    NormalizerNfdTablesV1
);

impl DataProvider<CollationReorderingV1> for AndroidJaProvider {
    fn load(&self, req: DataRequest) -> Result<DataResponse<CollationReorderingV1>, DataError> {
        let mut response = DataProvider::<CollationReorderingV1>::load(&Baked, req)?;
        if req.id.locale.language != language!("ja") {
            return Ok(response);
        }
        let cldr = response.payload.get();
        let table: Vec<u8> = cldr.reorder_table.iter().collect();
        if let Some(table) = android_table(&table) {
            response.payload = DataPayload::from_owned(CollationReordering {
                min_high_no_reorder: cldr.min_high_no_reorder,
                reorder_table: ZeroVec::alloc_from_slice(&table),
                reorder_ranges: cldr.reorder_ranges.clone().into_owned(),
            });
        }
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La tabla de ICU4X para el japonés tiene la disposición esperada, así
    /// que se aplica la de Android. Si una actualización de los datos de
    /// ICU4X mueve los bytes iniciales, esta prueba falla y hay que revisar
    /// las constantes.
    #[test]
    fn baked_ja_table_has_expected_layout() {
        let locale: icu_locale_core::LanguageIdentifier = "ja".parse().unwrap();
        let dl = DataLocale::from(&locale);
        let req = DataRequest {
            id: DataIdentifierBorrowed::for_locale(&dl),
            ..Default::default()
        };
        let cldr = DataProvider::<CollationReorderingV1>::load(&Baked, req).unwrap();
        let table: Vec<u8> = cldr.payload.get().reorder_table.iter().collect();
        let android = android_table(&table).expect("disposición de bytes de CLDR 49");
        assert_eq!(android[0x7D], FIRST_REORDERABLE);
        assert_eq!(android[0x82], FIRST_REORDERABLE + 1);
        assert_eq!(android[usize::from(LATIN.0)], 0xA5);
        assert_eq!(android[0x61], 0xDA);
        assert_eq!(android[0x30], 0xAB);
    }
}
