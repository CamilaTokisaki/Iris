use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Lang {
    Ru = 0,
    En = 1,
    UwuRu = 2,
    UwuEn = 3,
}

pub const LANGS: [Lang; 4] = [Lang::Ru, Lang::En, Lang::UwuRu, Lang::UwuEn];

impl Lang {
    pub fn title(self) -> &'static str {
        match self {
            Lang::Ru => "Русский",
            Lang::En => "English",
            Lang::UwuRu => "UwU Русский",
            Lang::UwuEn => "UwU English",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
            Lang::UwuRu => "uwu-ru",
            Lang::UwuEn => "uwu-en",
        }
    }

    fn parse(s: &str) -> Option<Lang> {
        let s = s.trim().to_lowercase();
        LANGS.into_iter().find(|l| l.code() == s)
    }

    fn plain(self) -> Lang {
        match self {
            Lang::UwuRu => Lang::Ru,
            Lang::UwuEn => Lang::En,
            l => l,
        }
    }
}

static CUR: AtomicU8 = AtomicU8::new(0);

pub fn lang() -> Lang {
    LANGS[CUR.load(Ordering::Relaxed) as usize % 4]
}

pub fn set(l: Lang) {
    CUR.store(l as u8, Ordering::Relaxed);
    if let Ok(mut c) = cache().lock() {
        c.clear();
    }
}

pub fn save(l: Lang) {
    set(l);
    let _ = std::fs::write(file(), l.code());
}

fn file() -> std::path::PathBuf {
    crate::fulltest::default_dir().join(".iris-lang")
}

pub fn init() {
    let args: Vec<String> = std::env::args().collect();
    let arg = args
        .iter()
        .enumerate()
        .find_map(|(i, a)| match a.strip_prefix("--lang") {
            Some("") => args.get(i + 1).cloned(),
            Some(v) => v.strip_prefix('=').map(str::to_string),
            None => None,
        });
    let l = arg
        .and_then(|a| Lang::parse(&a))
        .or_else(|| Lang::parse(&std::env::var("IRIS_LANG").ok()?))
        .or_else(|| Lang::parse(&std::fs::read_to_string(file()).ok()?))
        .unwrap_or_else(system);
    set(l);
}

#[cfg(windows)]
fn system() -> Lang {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }

    if unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x19 {
        Lang::Ru
    } else {
        Lang::En
    }
}

#[cfg(not(windows))]
fn system() -> Lang {
    let s = if cfg!(target_os = "macos") {
        crate::util::cmd("defaults")
            .args(["read", "-g", "AppleLanguages"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
            .lines()
            .find(|l| l.contains(char::is_alphabetic))
            .unwrap_or_default()
            .to_string()
    } else {
        std::env::var("LANG").unwrap_or_default()
    };
    let s = s.trim().trim_matches('"').to_lowercase();
    if s.is_empty() || s.starts_with("ru") {
        Lang::Ru
    } else {
        Lang::En
    }
}

struct Template {
    parts: Vec<&'static str>,
    en: &'static str,

    letters: usize,
}

struct Dict {
    exact: HashMap<String, &'static str>,
    templates: Vec<Template>,

    phrases: HashMap<String, Vec<(String, &'static str)>>,
}

fn cyr(c: char) -> bool {
    matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё')
}

fn has_cyr(s: &str) -> bool {
    s.chars().any(cyr)
}

fn first_word(s: &str) -> &str {
    let end = s.find(|c: char| !cyr(c)).unwrap_or(s.len());
    &s[..end]
}

fn dict() -> &'static Dict {
    static D: OnceLock<Dict> = OnceLock::new();
    D.get_or_init(|| {
        let mut d = Dict {
            exact: HashMap::new(),
            templates: vec![],
            phrases: HashMap::new(),
        };
        for l in include_str!("../assets/lang/en.tsv").lines() {
            let Some((ru, en)) = l.split_once('\t') else {
                continue;
            };
            if ru.contains("{}") {
                d.templates.push(Template {
                    parts: ru.split("{}").collect(),
                    en,
                    letters: ru.chars().filter(|c| cyr(*c)).count(),
                });
            } else {
                d.exact.entry(ru.to_string()).or_insert(en);

                let edge = |c: char| "(),-: «»".contains(c);
                let (ru, en) = if ru.starts_with(cyr) {
                    (ru, en)
                } else {
                    (
                        ru.trim_matches(edge),
                        en.trim_matches(|c: char| edge(c) || c == '"'),
                    )
                };
                if ru.starts_with(cyr) {
                    let v = d.phrases.entry(first_word(ru).to_string()).or_default();
                    v.push((ru.to_string(), en));
                }
            }
        }
        d.templates
            .sort_by_key(|t| std::cmp::Reverse((t.letters, t.parts.len())));
        for v in d.phrases.values_mut() {
            v.sort_by_key(|x| std::cmp::Reverse(x.0.len()));
        }
        d
    })
}

fn cache() -> &'static Mutex<HashMap<String, String>> {
    static C: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

pub fn tr(s: &str) -> String {
    let l = lang();
    if l == Lang::Ru || !has_cyr(s) {
        return s.to_string();
    }
    if let Some(t) = cache().lock().ok().and_then(|c| c.get(s).cloned()) {
        return t;
    }
    let t = to(l, s);
    if let Ok(mut c) = cache().lock() {
        if c.len() > 20_000 {
            c.clear();
        }
        c.insert(s.to_string(), t.clone());
    }
    t
}

pub fn tr_plain(s: &str) -> String {
    to(lang().plain(), s)
}

pub fn is_en() -> bool {
    lang().plain() == Lang::En
}

fn to(l: Lang, s: &str) -> String {
    match l {
        Lang::Ru => s.to_string(),
        Lang::UwuRu => uwu_ru(s),
        Lang::En | Lang::UwuEn => {
            let uwu = l == Lang::UwuEn;
            s.split('\n')
                .map(|x| en(x, uwu, 0))
                .collect::<Vec<_>>()
                .join("\n")
        }
    }
}

fn out(t: &str, uwu: bool) -> String {
    if uwu { uwu_en(t) } else { t.to_string() }
}

fn en(s: &str, uwu: bool, depth: u8) -> String {
    if !has_cyr(s) {
        return s.to_string();
    }
    let t = s.trim();
    let lead = &s[..s.len() - s.trim_start().len()];
    let tail = &s[s.trim_end().len()..];
    format!(
        "{lead}{}{tail}",
        whole(t, uwu, depth).unwrap_or_else(|| pieces(t, uwu, depth))
    )
}

fn whole(t: &str, uwu: bool, depth: u8) -> Option<String> {
    let d = dict();
    if let Some(e) = d.exact.get(t) {
        return Some(out(e, uwu));
    }
    if depth > 6 {
        return None;
    }
    for p in &d.templates {
        let Some(v) = captures(t, &p.parts) else {
            continue;
        };

        if v.iter().any(|x| sentence(x).is_some()) {
            continue;
        }

        if p.letters < 6 && v.iter().any(|x| has_cyr(x)) {
            continue;
        }
        if p.letters < 5 && v.iter().any(|x| x.trim().contains(' ')) {
            continue;
        }
        let mut o = String::new();
        for (i, lit) in p.en.split("{}").enumerate() {
            if i > 0 {
                o.push_str(&en(v.get(i - 1)?, uwu, depth + 1));
            }
            o.push_str(&out(lit, uwu));
        }
        return Some(o);
    }
    None
}

fn sentence(s: &str) -> Option<usize> {
    s.match_indices(". ")
        .map(|(i, _)| i + 2)
        .find(|i| s[*i..].starts_with(|c: char| cyr(c) && c.is_uppercase()))
}

fn captures<'a>(s: &'a str, parts: &[&str]) -> Option<Vec<&'a str>> {
    let mut rest = s.strip_prefix(parts[0])?;
    let mut v = vec![];
    for (i, p) in parts.iter().enumerate().skip(1) {
        let last = i + 1 == parts.len();
        let at = if last {
            rest.ends_with(p).then(|| rest.len() - p.len())?
        } else if p.is_empty() {
            0
        } else {
            rest.find(p)?
        };
        v.push(&rest[..at]);
        rest = &rest[at + p.len()..];
    }
    Some(v)
}

fn pieces(t: &str, uwu: bool, depth: u8) -> String {
    if depth <= 6 {
        let body = t.trim_start_matches(|c: char| !c.is_alphabetic());
        let mark = &t[..t.len() - body.len()];
        if !mark.trim_end().ends_with(|c: char| c.is_ascii_digit())
            && mark.ends_with(' ')
            && !body.is_empty()
        {
            return format!("{mark}{}", en(body, uwu, depth + 1));
        }

        if let Some(k) = sentence(t) {
            let (a, b) = t.split_at(k);
            return format!(
                "{} {}",
                en(a.trim_end(), uwu, depth + 1),
                en(b, uwu, depth + 1)
            );
        }

        if let Some((a, b, e)) = long_phrase(t) {
            return format!(
                "{}{}{}",
                en(&t[..a], uwu, depth + 1),
                out(e, uwu),
                en(&t[b..], uwu, depth + 1)
            );
        }
        for sep in [". ", "; ", ", ", " - ", ": ", " ("] {
            if !t.contains(sep) {
                continue;
            }
            let n = t.matches(sep).count();
            let v: Vec<String> = t
                .split(sep)
                .enumerate()
                .map(|(i, x)| {
                    if sep == ". " && i < n {
                        let mut e = en(&format!("{x}."), uwu, depth + 1);
                        if e.ends_with('.') {
                            e.pop();
                        }
                        e
                    } else {
                        en(x, uwu, depth + 1)
                    }
                })
                .collect();
            return v.join(sep);
        }
    }
    words(t, uwu)
}

fn long_phrase(t: &str) -> Option<(usize, usize, &'static str)> {
    let d = dict();
    let mut prev = ' ';
    for (i, c) in t.char_indices() {
        if cyr(c) && !prev.is_alphanumeric() {
            let rest = &t[i..];
            let hit = d.phrases.get(first_word(rest)).and_then(|v| {
                v.iter().find(|(ru, _)| {
                    ru.chars().count() >= 14
                        && ru.contains(' ')
                        && rest.starts_with(ru.as_str())
                        && !rest[ru.len()..].starts_with(char::is_alphanumeric)
                })
            });
            if let Some((ru, e)) = hit {
                return Some((i, i + ru.len(), e));
            }
        }
        prev = c;
    }
    None
}

fn words(t: &str, uwu: bool) -> String {
    let d = dict();
    let mut o = String::new();
    let mut i = 0;
    let mut prev = ' ';
    while i < t.len() {
        let rest = &t[i..];
        let c = rest.chars().next().unwrap_or(' ');
        if cyr(c) && !prev.is_alphanumeric() {
            let w = first_word(rest);
            let hit = d.phrases.get(w).and_then(|v| {
                v.iter().find(|(ru, _)| {
                    rest.starts_with(ru.as_str())
                        && !rest[ru.len()..].starts_with(char::is_alphanumeric)
                        && (ru.chars().count() > 1
                            || t[..i].trim_end().ends_with(|c: char| c.is_ascii_digit()))
                })
            });
            if let Some((ru, e)) = hit {
                o.push_str(&out(e, uwu));
                i += ru.len();
            } else {
                o.push_str(w);
                i += w.len();
            }
            prev = 'x';
            continue;
        }
        o.push(c);
        prev = c;
        i += c.len_utf8();
    }
    o
}

fn each_word(s: &str, ok: impl Fn(char) -> bool, f: impl Fn(&str) -> String) -> String {
    let mut o = String::new();
    let mut w = String::new();
    let flush = |w: &mut String, o: &mut String| {
        let abbr = w.chars().count() < 3 || w.chars().skip(1).any(char::is_uppercase);
        if abbr {
            o.push_str(w);
        } else {
            o.push_str(&f(w));
        }
        w.clear();
    };
    for c in s.chars() {
        if ok(c) {
            w.push(c);
        } else {
            flush(&mut w, &mut o);
            o.push(c);
        }
    }
    flush(&mut w, &mut o);
    o
}

fn face(s: &str) -> &'static str {
    const F: [&str; 5] = ["UwU", "OwO", ">w<", "^w^", "nya~"];
    let n = s.chars().count();
    if n < 28 || !s.ends_with(['.', '!', '?']) {
        return "";
    }
    F[s.bytes().map(usize::from).sum::<usize>() % F.len()]
}

fn with_face(s: String, orig: &str) -> String {
    match face(orig) {
        "" => s,
        f => format!("{s} {f}"),
    }
}

fn uwu_ru(s: &str) -> String {
    let t = each_word(s, cyr, |w| {
        let mut o = String::new();
        let c: Vec<char> = w.chars().collect();
        for (i, x) in c.iter().enumerate() {
            let after_n = i > 0 && matches!(c[i - 1], 'н' | 'Н');
            o.push(match x {
                'р' | 'л' => 'в',
                'Р' | 'Л' => 'В',
                'а' if after_n => 'я',
                'у' if after_n => 'ю',
                x => *x,
            });
        }
        o
    });
    with_face(t, s)
}

fn uwu_en(s: &str) -> String {
    let t = each_word(
        s,
        |c| c.is_ascii_alphabetic(),
        |w| {
            if w.eq_ignore_ascii_case("low") {
                return format!("{w}o");
            }
            let mut o = String::new();
            let c: Vec<char> = w.chars().collect();
            for (i, x) in c.iter().enumerate() {
                match x {
                    'r' | 'l' => o.push('w'),
                    'R' | 'L' => o.push('W'),
                    'n' | 'N' if matches!(c.get(i + 1), Some('a' | 'o' | 'u')) => {
                        o.push(*x);
                        o.push('y');
                    }
                    x => o.push(*x),
                }
            }
            o
        },
    );
    with_face(t, s)
}

use eframe::egui::{self, Response, RichText, Ui, WidgetText};

pub fn rich(s: impl Into<String>) -> RichText {
    RichText::new(tr(&s.into()))
}

pub trait Text {
    fn shown(self) -> WidgetText;
}
impl Text for &str {
    fn shown(self) -> WidgetText {
        tr(self).into()
    }
}
impl Text for String {
    fn shown(self) -> WidgetText {
        tr(&self).into()
    }
}
impl Text for &String {
    fn shown(self) -> WidgetText {
        tr(self).into()
    }
}
impl Text for std::borrow::Cow<'_, str> {
    fn shown(self) -> WidgetText {
        tr(&self).into()
    }
}
impl Text for RichText {
    fn shown(self) -> WidgetText {
        self.into()
    }
}

pub trait UiText {
    fn tlabel(&mut self, t: impl Text) -> Response;
    fn tbutton(&mut self, t: impl Text) -> Response;
    fn tsmall_button(&mut self, t: impl Text) -> Response;
    fn tcheckbox(&mut self, v: &mut bool, t: impl Text) -> Response;
    fn tradio<V: PartialEq>(&mut self, v: &mut V, alt: V, t: impl Text) -> Response;
    fn tselect<V: PartialEq>(&mut self, v: &mut V, alt: V, t: impl Text) -> Response;
}

impl UiText for Ui {
    fn tlabel(&mut self, t: impl Text) -> Response {
        self.label(t.shown())
    }
    fn tbutton(&mut self, t: impl Text) -> Response {
        self.button(t.shown())
    }
    fn tsmall_button(&mut self, t: impl Text) -> Response {
        self.add(egui::Button::new(t.shown()).small())
    }
    fn tcheckbox(&mut self, v: &mut bool, t: impl Text) -> Response {
        self.checkbox(v, t.shown())
    }
    fn tradio<V: PartialEq>(&mut self, v: &mut V, alt: V, t: impl Text) -> Response {
        self.radio_value(v, alt, t.shown())
    }
    fn tselect<V: PartialEq>(&mut self, v: &mut V, alt: V, t: impl Text) -> Response {
        self.selectable_value(v, alt, t.shown())
    }
}

pub fn command(c: clap::Command) -> clap::Command {
    let about = c.get_about().map(|a| tr(&a.to_string()));
    let mut c = c.mut_args(|a| {
        let h = a.get_help().map(|h| tr(&h.to_string()));
        match h {
            Some(h) => a.help(h),
            None => a,
        }
    });
    if let Some(a) = about {
        c = c.about(a);
    }
    let names: Vec<String> = c
        .get_subcommands()
        .map(|x| x.get_name().to_string())
        .collect();
    for n in names {
        c = c.mut_subcommand(n, command);
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(s: &str) -> String {
        to(Lang::En, s)
    }

    #[test]
    fn dictionary_is_consistent() {
        for l in include_str!("../assets/lang/en.tsv").lines() {
            let (ru, en) = l.split_once('\t').expect(l);
            assert_eq!(ru.matches("{}").count(), en.matches("{}").count(), "{ru}");
            assert!(!has_cyr(en), "{en}");
            for bad in ['—', '–', '…', '≈'] {
                assert!(!en.contains(bad), "{en}");
            }
        }
    }

    #[test]
    fn translates_templates_and_joined_text() {
        assert_eq!(e("Сводка"), "Summary");
        assert_eq!(
            e("потери 0% (0 из 10), задержка 1.0 мс, макс 1.0 мс, разброс -"),
            "loss 0% (0 of 10), latency 1.0 ms, max 1.0 ms, jitter -"
        );
        assert_eq!(e("16.0 ГБ, DDR4, 2400 МГц"), "16.0 GB, DDR4, 2400 MHz");
        assert_eq!(e("APPLE SSD: износ 92%"), "APPLE SSD: wear 92%");
        assert_eq!(e("1 синий экран за 30 дней"), "1 blue screen in 30 days");
        assert_eq!(e("a.exe падал 3 раза"), "a.exe crashed 3 times");
        assert_eq!(e("Память графики?"), "Memory графики?");
        assert_eq!(
            e(
                "Батарея исправна (93% ёмкости). Не дают уснуть: Steam. Их лучше закрывать, когда не нужны."
            ),
            "The battery is healthy (93% capacity). Preventing sleep: Steam. Close them when not needed."
        );
        assert_eq!(
            e("требует внимания - Мало места на /"),
            "needs attention - Low space on /"
        );
        assert_eq!(
            e("1. Выключайте через меню, не удерживая кнопку питания."),
            "1. Shut down from the menu, do not hold the power button."
        );
        assert_eq!(e("2 ч 5 мин"), "2 h 5 min");
        assert_eq!(e("-9.5 Вт (разряд)"), "-9.5 W (discharge)");
        assert_eq!(e("Intel Core i7"), "Intel Core i7");
    }

    #[test]
    fn complaint_chips_work_in_english() {
        for c in crate::gui::COMPLAINTS {
            let (ru, en) = (crate::complaint::topics(c), crate::complaint::topics(&e(c)));
            assert!(!ru.is_empty() && ru == en, "{c}: {ru:?} {en:?} ({})", e(c));
        }
    }

    #[test]
    fn uwu_keeps_data_intact() {
        assert_eq!(uwu_ru("Проверка"), "Пвовевка");
        let r = to(Lang::UwuRu, "Накопитель: APPLE SSD AP0256Z, 245.1 ГБ");
        assert!(r.contains("APPLE SSD AP0256Z, 245.1 ГБ"), "{r}");
        let r = to(Lang::UwuEn, "Накопитель: APPLE SSD Lexar");
        assert!(r.contains("APPLE SSD Lexar"), "{r}");
        assert_eq!(to(Lang::UwuEn, "Оперативная память"), "RAM");
        assert!(to(Lang::UwuEn, "Собираю данные...").starts_with("Cowwecting"));
    }

    #[test]
    #[ignore]
    fn untranslated() {
        fn walk(v: &serde_json::Value) {
            match v {
                serde_json::Value::String(s) if has_cyr(&e(s)) => println!("{s}\n   {}", e(s)),
                serde_json::Value::Array(a) => a.iter().for_each(walk),
                serde_json::Value::Object(o) => o.values().for_each(walk),
                _ => {}
            }
        }
        let f = std::fs::read_to_string(std::env::var("IRIS_REPORT").unwrap()).unwrap();
        walk(&serde_json::from_str(&f).unwrap());
    }
}
