//! Brazilian Portuguese and English. Every user-facing text is written as a pair at the place it
//! is used: `t!("Salvar", "Save")` for a plain text, `tf!("{n} aviso(s)", "{n} warning(s)", ...)`
//! for a formatted one. Both halves of a `tf!` go through `format!`, so the compiler checks that
//! their placeholders and arguments agree; `t!`/`tf!` pairs cannot miss a language. The language
//! can change at run time (Configurações -> Idioma / Language); technical tokens (VICTORY_*
//! names, paths, pad names like MoveUp/RT, error codes) are not translated.
#[cfg(not(test))]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(not(test))]
static EN: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    /// Tests run in parallel threads: each has its own language (Portuguese unless it sets one).
    static TEST_EN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    PtBr,
    En,
}

impl Lang {
    /// "pt-BR" or "en" (the value saved in project-alpha.json and `--lang` takes).
    pub fn code(self) -> &'static str {
        match self {
            Lang::PtBr => "pt-BR",
            Lang::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        match code.trim().to_ascii_lowercase().as_str() {
            "pt" | "pt-br" | "pt_br" | "portugues" | "português" => Some(Lang::PtBr),
            "en" | "en-us" | "en_us" | "english" => Some(Lang::En),
            _ => None,
        }
    }

    /// Windows' display language: Portuguese -> Português, anything else -> English.
    pub fn from_windows() -> Lang {
        if crate::win::ui_language_is_portuguese() {
            Lang::PtBr
        } else {
            Lang::En
        }
    }
}

pub fn set(lang: Lang) {
    #[cfg(test)]
    TEST_EN.with(|c| c.set(lang == Lang::En));
    #[cfg(not(test))]
    EN.store(lang == Lang::En, Ordering::Relaxed);
}

#[inline]
pub fn en() -> bool {
    #[cfg(test)]
    return TEST_EN.with(|c| c.get());
    #[cfg(not(test))]
    EN.load(Ordering::Relaxed)
}

/// A plain text in the current language: `t!("Salvar", "Save")`.
#[macro_export]
macro_rules! t {
    ($pt:literal, $en:literal $(,)?) => {
        if $crate::i18n::en() {
            $en
        } else {
            $pt
        }
    };
}

/// A formatted text in the current language: `tf!("{n} itens", "{n} items")` (arguments after
/// the two templates go to both, as in `format!`).
#[macro_export]
macro_rules! tf {
    ($pt:literal, $en:literal $(, $args:expr)* $(,)?) => {
        if $crate::i18n::en() {
            format!($en $(, $args)*)
        } else {
            format!($pt $(, $args)*)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_switch_with_the_language() {
        set(Lang::En);
        assert_eq!(t!("Salvar", "Save"), "Save");
        let n = 3;
        assert_eq!(tf!("{n} aviso(s)", "{n} warning(s)"), "3 warning(s)");
        assert_eq!(tf!("{} de {}", "{} of {}", 1, 2), "1 of 2");
        set(Lang::PtBr);
        assert_eq!(t!("Salvar", "Save"), "Salvar");
        assert_eq!(Lang::from_code("EN"), Some(Lang::En));
        assert_eq!(Lang::from_code("pt-BR"), Some(Lang::PtBr));
        assert_eq!(Lang::from_code("fr"), None);
    }

    /// No Portuguese text left outside a `t!`/`tf!` pair in the files with user-facing text:
    /// a literal with Portuguese letters (ã, ç, é, ...) must be the first half of a pair.
    #[test]
    fn no_portuguese_outside_pairs() {
        let accents = ['ã', 'õ', 'ç', 'á', 'é', 'í', 'ó', 'ú', 'â', 'ê', 'ô', 'à'];
        let files = [
            ("ui.rs", include_str!("ui.rs")),
            ("app.rs", include_str!("app.rs")),
            ("checks.rs", include_str!("checks.rs")),
            ("rules.rs", include_str!("rules.rs")),
            ("exitreason.rs", include_str!("exitreason.rs")),
            ("keys.rs", include_str!("keys.rs")),
            ("pad.rs", include_str!("pad.rs")),
            ("padart.rs", include_str!("padart.rs")),
            ("theme.rs", include_str!("theme.rs")),
            ("update.rs", include_str!("update.rs")),
            ("launch.rs", include_str!("launch.rs")),
            ("jobs.rs", include_str!("jobs.rs")),
            ("history.rs", include_str!("history.rs")),
            ("saves.rs", include_str!("saves.rs")),
            ("graphics.rs", include_str!("graphics.rs")),
            ("headless.rs", include_str!("headless.rs")),
        ];
        let mut left = Vec::new();
        for (name, text) in files {
            let body = text.split("#[cfg(test)]").next().unwrap_or(text);
            let mut prev = "";
            for (n, line) in body.lines().enumerate() {
                let code = line.trim_start();
                let after_open = prev.ends_with("t!(") || prev.ends_with("tf!(");
                prev = line.trim_end();
                if code.starts_with("//") || (after_open && code.starts_with('"')) {
                    continue;
                }
                // each string literal on the line
                let mut rest = line;
                while let Some(a) = rest.find('"') {
                    let after = &rest[a + 1..];
                    let mut end = None;
                    let mut esc = false;
                    for (i, c) in after.char_indices() {
                        if esc {
                            esc = false;
                        } else if c == '\\' {
                            esc = true;
                        } else if c == '"' {
                            end = Some(i);
                            break;
                        }
                    }
                    let Some(e) = end else { break };
                    let lit = &after[..e];
                    let before = rest[..a].trim_end();
                    let first_half = before.ends_with("t!(") || before.ends_with("tf!(");
                    let second_half = before.ends_with(',') && (before.contains("t!(") || before.contains("tf!("));
                    // a language's own name is shown as it is in both languages
                    let own_name = lit == "Português";
                    if lit.contains(accents) && !first_half && !second_half && !own_name {
                        left.push(format!("{name}:{}: \"{lit}\"", n + 1));
                    }
                    rest = &after[e + 1..];
                }
            }
        }
        assert!(left.is_empty(), "Portuguese outside t!/tf!:\n{}", left.join("\n"));
    }
}
