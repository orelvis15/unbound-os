//! Lado Rust del oráculo de Launcher3 (`tests/reference/launcher-oracle`).
//!
//! Produce exactamente el mismo formato que `l3oracle.Main` en el dispositivo:
//!
//! ```text
//! cargo run --release -p unbound-app-launcher --example l3_oracle -- info
//! cargo run --release -p unbound-app-launcher --example l3_oracle -- probe OUT
//! cargo run --release -p unbound-app-launcher --example l3_oracle -- run CORPUS LOCALE OUT [DEV_OUT]
//! cargo run --release -p unbound-app-launcher --example l3_oracle -- normalization LANG...
//! cargo run --release -p unbound-app-launcher --example l3_oracle -- bench CORPUS N LOCALE...
//! ```
//!
//! `bench` mide en la máquina local el tiempo de crear `Matcher` y `Sorter`,
//! de ordenar las `N` primeras apps del corpus y de buscar cada consulta del
//! corpus sobre ellas.
//!
//! Con `DEV_OUT` (la salida del dispositivo para el mismo idioma) añade la
//! sección `#search_devorder`: la búsqueda sobre el orden de la lista que dio
//! el dispositivo, para separar las diferencias de búsqueda de las de orden.
//!
//! Las cadenas viajan como unidades UTF-16 en hexadecimal (4 dígitos cada
//! una). Es una herramienta de pruebas: escribe en ficheros el texto del
//! corpus sintético, nunca datos del usuario.

use std::fs;
use std::io::{BufWriter, Write};
use std::time::Instant;

use unbound_app_launcher::l3::character::{
    self, char_to_lower_case, get_type, is_han, is_letter_or_digit,
};
use unbound_app_launcher::l3::{
    AppKey, CaseLocale, Matcher, ProfileKind, ProfileState, SearchItem, Sorter, search,
};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

struct App {
    key: AppKey,
    profile: ProfileState,
}

struct Corpus {
    labels: Vec<Vec<u16>>,
    queries: Vec<Vec<u16>>,
    apps: Vec<App>,
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("info") => info(),
        Some("probe") if args.len() == 2 => probe(&args[1]),
        Some("run") if args.len() == 4 || args.len() == 5 => run(
            &args[1],
            &args[2],
            &args[3],
            args.get(4).map(String::as_str),
        ),
        Some("normalization") => normalization(&args[1..]),
        Some("bench") if args.len() >= 4 => bench(&args[1], args[2].parse()?, &args[3..]),
        _ => Err(
            "uso: l3_oracle info | probe OUT | run CORPUS LOCALE OUT [DEV_OUT] \
                  | normalization LANG... | bench CORPUS N LOCALE..."
                .into(),
        ),
    }
}

fn info() -> Res<()> {
    println!("icu4x icu_collator 2.4.1, icu_properties 2.4.0, icu_casemap 2.4.0");
    println!("data cldr 49.0.0 unicode 18.0.0 (icu_*_data 2.4.0)");
    Ok(())
}

fn normalization(languages: &[String]) -> Res<()> {
    for tag in languages {
        let sorter = Sorter::new(tag)?;
        println!("decomposition {tag} {}", i32::from(sorter.normalizes()));
    }
    Ok(())
}

fn bench(corpus_path: &str, n: usize, locales: &[String]) -> Res<()> {
    let c = read_corpus(corpus_path)?;
    let apps = &c.apps[..n.min(c.apps.len())];
    let keys: Vec<AppKey> = apps.iter().map(|a| a.key.clone()).collect();
    for locale in locales {
        let t = Instant::now();
        let matcher = Matcher::new(locale)?;
        let t_matcher = t.elapsed();
        let t = Instant::now();
        let sorter = Sorter::new(locale)?;
        let t_sorter = t.elapsed();

        let t = Instant::now();
        let order = sorter.sorted_indices(&keys);
        let t_sort = t.elapsed();

        let t = Instant::now();
        let mut found = 0usize;
        for q in &c.queries {
            let items = order.iter().map(|&i| SearchItem {
                title: &apps[i].key.label,
                package: &apps[i].key.package,
                profile: apps[i].profile,
            });
            found += search(&matcher, items, q).len();
        }
        let t_search = t.elapsed();
        let per_query = t_search.as_secs_f64() * 1e6 / c.queries.len() as f64;
        println!(
            "bench {locale} apps {} matcher_new_us {:.1} sorter_new_us {:.1} sort_us {:.1} \
             queries {} search_total_ms {:.1} search_per_query_us {per_query:.1} found {found}",
            apps.len(),
            t_matcher.as_secs_f64() * 1e6,
            t_sorter.as_secs_f64() * 1e6,
            t_sort.as_secs_f64() * 1e6,
            c.queries.len(),
            t_search.as_secs_f64() * 1e3,
        );
    }
    Ok(())
}

fn probe(out: &str) -> Res<()> {
    let mut w = BufWriter::with_capacity(1 << 20, fs::File::create(out)?);
    writeln!(w, "#type")?;
    rle(&mut w, 0x110000, get_type)?;
    writeln!(w, "#alnum")?;
    rle(&mut w, 0x110000, |cp| i32::from(is_letter_or_digit(cp)))?;
    writeln!(w, "#han")?;
    rle(&mut w, 0x110000, |cp| i32::from(is_han(cp)))?;
    writeln!(w, "#lower_c")?;
    rle(&mut w, 0x10000, |c| {
        i32::from(character::is_lower_case(c as u16))
    })?;
    writeln!(w, "#upper_c")?;
    rle(&mut w, 0x10000, |c| {
        i32::from(character::is_upper_case(c as u16))
    })?;
    writeln!(w, "#title_c")?;
    rle(&mut w, 0x10000, |c| {
        i32::from(character::is_title_case(c as u16))
    })?;
    writeln!(w, "#tolower_c")?;
    for c in 0..=u16::MAX {
        let l = char_to_lower_case(c);
        if l != c {
            writeln!(w, "{c:x} {l:x}")?;
        }
    }
    for tag in ["en", "tr", "lt"] {
        let case = CaseLocale::new(tag);
        writeln!(w, "#tolower_{tag}")?;
        for cp in 0..0x110000u32 {
            let s = to_chars(cp);
            let l = case.to_lower_case(&s);
            if l != s {
                writeln!(w, "{cp:x} {}", hex(&l))?;
            }
        }
    }
    w.flush()?;
    Ok(())
}

/// `Character.toChars(cp)`: un sustituto suelto queda como una sola unidad.
fn to_chars(cp: u32) -> Vec<u16> {
    match char::from_u32(cp) {
        Some(c) => c.encode_utf16(&mut [0; 2]).to_vec(),
        None => vec![cp as u16],
    }
}

fn rle(w: &mut impl Write, end: u32, f: impl Fn(u32) -> i32) -> Res<()> {
    let mut last = i32::MIN;
    for cp in 0..end {
        let v = f(cp);
        if v != last {
            writeln!(w, "{cp:x} {v}")?;
            last = v;
        }
    }
    Ok(())
}

fn run(corpus_path: &str, locale: &str, out: &str, dev_out: Option<&str>) -> Res<()> {
    let c = read_corpus(corpus_path)?;
    let t_build = Instant::now();
    let matcher = Matcher::new(locale)?;
    let matcher_space = Matcher::new_space_only(locale)?;
    let sorter = Sorter::new(locale)?;
    eprintln!("time build {} us", t_build.elapsed().as_micros());
    let mut w = BufWriter::with_capacity(1 << 20, fs::File::create(out)?);
    let mut t = Instant::now();

    writeln!(w, "#lower")?;
    for s in c.labels.iter().chain(c.queries.iter()) {
        writeln!(w, "{}", hex(&matcher.lower(s)))?;
    }
    t = lap("lower", t);

    writeln!(w, "#breaks")?;
    for s in &c.labels {
        writeln!(w, "{}", join(&matcher.breakpoints(s)))?;
    }
    writeln!(w, "#breaks_space")?;
    for s in &c.labels {
        writeln!(w, "{}", join(&matcher_space.breakpoints(s)))?;
    }
    t = lap("breaks", t);

    for (name, m) in [("matches", &matcher), ("matches_space", &matcher_space)] {
        writeln!(w, "#{name}")?;
        let mut line = String::with_capacity(c.labels.len() + 1);
        for q in &c.queries {
            line.clear();
            for l in &c.labels {
                line.push(if m.matches(q, l) { '1' } else { '0' });
            }
            writeln!(w, "{line}")?;
        }
        t = lap(name, t);
    }

    writeln!(w, "#label_cmp")?;
    let mut line = String::new();
    for (i, a) in c.labels.iter().enumerate() {
        line.clear();
        for b in &c.labels[i + 1..] {
            line.push(sign(sorter.compare_labels(a, b)));
        }
        writeln!(w, "{line}")?;
    }
    t = lap("label_cmp", t);

    writeln!(w, "#app_cmp")?;
    for (i, a) in c.apps.iter().enumerate() {
        line.clear();
        for (j, b) in c.apps.iter().enumerate() {
            if i != j {
                line.push(sign(sorter.compare(&a.key, &b.key)));
            }
        }
        writeln!(w, "{line}")?;
    }
    t = lap("app_cmp", t);

    let keys: Vec<AppKey> = c.apps.iter().map(|a| a.key.clone()).collect();
    let sorted = sorter.sorted_indices(&keys);
    writeln!(w, "#sorted")?;
    writeln!(w, "{}", join_usize(&sorted))?;
    t = lap("sorted", t);

    writeln!(w, "#search")?;
    for q in &c.queries {
        let items = sorted.iter().map(|&i| SearchItem {
            title: &c.apps[i].key.label,
            package: &c.apps[i].key.package,
            profile: c.apps[i].profile,
        });
        let ids: Vec<usize> = search(&matcher, items, q)
            .into_iter()
            .map(|p| sorted[p])
            .collect();
        writeln!(w, "{}", join_usize(&ids))?;
    }
    t = lap("search", t);

    if let Some(dev_out) = dev_out {
        let text = fs::read_to_string(dev_out)?;
        let line = text
            .split('\n')
            .skip_while(|l| *l != "#sorted")
            .nth(1)
            .ok_or("la salida del dispositivo no tiene #sorted")?;
        let dev_sorted = line
            .split(',')
            .filter(|x| !x.is_empty())
            .map(str::parse::<usize>)
            .collect::<Result<Vec<_>, _>>()?;
        writeln!(w, "#search_devorder")?;
        for q in &c.queries {
            let items = dev_sorted.iter().map(|&i| SearchItem {
                title: &c.apps[i].key.label,
                package: &c.apps[i].key.package,
                profile: c.apps[i].profile,
            });
            let ids: Vec<usize> = search(&matcher, items, q)
                .into_iter()
                .map(|p| dev_sorted[p])
                .collect();
            writeln!(w, "{}", join_usize(&ids))?;
        }
        lap("search_devorder", t);
    }
    w.flush()?;
    Ok(())
}

fn lap(what: &str, t0: Instant) -> Instant {
    eprintln!("time {what} {} ms", t0.elapsed().as_millis());
    Instant::now()
}

fn sign(o: core::cmp::Ordering) -> char {
    match o {
        core::cmp::Ordering::Less => '<',
        core::cmp::Ordering::Equal => '=',
        core::cmp::Ordering::Greater => '>',
    }
}

fn join(v: &[i32]) -> String {
    v.iter().map(i32::to_string).collect::<Vec<_>>().join(",")
}

fn join_usize(v: &[usize]) -> String {
    v.iter().map(usize::to_string).collect::<Vec<_>>().join(",")
}

fn hex(s: &[u16]) -> String {
    s.iter().map(|u| format!("{u:04x}")).collect()
}

fn unhex(h: &str) -> Res<Vec<u16>> {
    if h == "-" {
        return Ok(Vec::new());
    }
    if !h.len().is_multiple_of(4) {
        return Err(format!("hex inválido: {h}").into());
    }
    (0..h.len() / 4)
        .map(|i| Ok(u16::from_str_radix(&h[4 * i..4 * i + 4], 16)?))
        .collect()
}

fn read_corpus(path: &str) -> Res<Corpus> {
    let text = fs::read_to_string(path)?;
    let mut lines = text.split('\n');
    let mut next = || lines.next().ok_or("corpus truncado");
    if next()? != "L3CORPUS 1" {
        return Err("cabecera de corpus inválida".into());
    }
    let count = |line: &str, key: &str| -> Res<usize> {
        match line.split_once(' ') {
            Some((k, n)) if k == key => Ok(n.parse()?),
            _ => Err(format!("se esperaba {key}").into()),
        }
    };
    let n = count(next()?, "labels")?;
    let labels = (0..n).map(|_| unhex(next()?)).collect::<Res<Vec<_>>>()?;
    let n = count(next()?, "queries")?;
    let queries = (0..n).map(|_| unhex(next()?)).collect::<Res<Vec<_>>>()?;
    let n = count(next()?, "apps")?;
    let mut apps = Vec::with_capacity(n);
    for _ in 0..n {
        let f: Vec<&str> = next()?.split(' ').collect();
        if f.len() != 8 {
            return Err("línea de app inválida".into());
        }
        let label = labels
            .get(f[0].parse::<usize>()?)
            .ok_or("etiqueta inexistente")?;
        let kind = match f[5] {
            "m" => ProfileKind::Main,
            "w" => ProfileKind::Work,
            "p" => ProfileKind::Private,
            "c" => ProfileKind::Other,
            k => return Err(format!("tipo de perfil desconocido: {k}").into()),
        };
        apps.push(App {
            key: AppKey {
                label: label.clone(),
                package: unhex(f[1])?,
                class: unhex(f[2])?,
                user_serial: f[3].parse()?,
                is_own_user: f[4] == "1",
            },
            profile: ProfileState {
                kind,
                unlocked: f[6] == "1",
                quiet_mode: f[7] == "1",
            },
        });
    }
    if next()? != "end" {
        return Err("corpus sin terminador".into());
    }
    Ok(Corpus {
        labels,
        queries,
        apps,
    })
}
