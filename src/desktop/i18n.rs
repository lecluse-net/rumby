//! Only interface messages are translated. Media metadata and protocol keys stay untouched.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{
    LazyLock,
    atomic::{AtomicUsize, Ordering},
};

type Catalog = HashMap<String, String>;

macro_rules! languages {
    ($($id:ident, $code:literal, $name:literal;)+) => {
        #[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub(crate) enum Language {
            #[serde(rename="fr")]
            French,
            $(#[serde(rename=$code)] $id,)+
            #[default]
            #[serde(rename="system", other)]
            System,
        }

        impl Language {
            pub const ALL: &[Self] = &[Self::French, $(Self::$id,)+];
            pub fn name(self) -> &'static str {
                match self {
                    Self::French => "Français",
                    $(Self::$id => $name,)+
                    Self::System => tr("Langue du système"),
                }
            }

            fn from_locale(value:&str) -> Option<Self> {
                let tag = value.trim().split(['-', '_', '.', '@']).next()?.to_ascii_lowercase();
                match tag.as_str() {
                    "fr" => Some(Self::French),
                    "no" | "nn" => Some(Self::Nb),
                    "c" | "posix" => Some(Self::En),
                    $($code => Some(Self::$id),)+
                    _ => None,
                }
            }

            fn messages(self) -> Option<&'static Catalog> {
                match self {
                    $(Self::$id => {
                        static MESSAGES: LazyLock<Catalog> = LazyLock::new(|| {
                            serde_json::from_str(include_str!(concat!("locales/", $code, ".json")))
                                .expect(concat!("invalid translation file: ",$code))
                        });
                        Some(&MESSAGES)
                    },)+
                    _ => None,
                }
            }
        }
    }
}

languages! {

    En, "en", "English";
    De, "de", "Deutsch";
    Es, "es", "Español";
    It, "it", "Italiano";
    Pt, "pt", "Português";
    Nl, "nl", "Nederlands";
    Pl, "pl", "Polski";
    Sv, "sv", "Svenska";
    Da, "da", "Dansk";
    Nb, "nb", "Norsk bokmål";
    Fi, "fi", "Suomi";
    Cs, "cs", "Čeština";
    Ro, "ro", "Română";
    Hu, "hu", "Magyar";
    El, "el", "Ελληνικά";
    Tr, "tr", "Türkçe";
    Uk, "uk", "Українська";
    Ru, "ru", "Русский";
    Ca, "ca", "Català";
}

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static SYSTEM: LazyLock<Language> = LazyLock::new(|| detect().unwrap_or(Language::En));

impl Language {
    pub fn resolved(self) -> Self {
        if self == Self::System { *SYSTEM } else { self }
    }
    pub fn activate(self) {
        CURRENT.store(self.resolved() as usize, Ordering::Relaxed);
    }
    pub fn current() -> Self {
        Self::ALL[CURRENT.load(Ordering::Relaxed)]
    }
    fn lookup(self, key: &'static str) -> &'static str {
        self.messages()
            .and_then(|m| m.get(key))
            .map_or(key, String::as_str)
    }
}

#[cfg(target_os = "macos")]
fn detect() -> Option<Language> {
    let output = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout)
        .split(['"', ',', '(', ')'])
        .find_map(Language::from_locale)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn detect() -> Option<Language> {
    ["LC_ALL", "LANGUAGE", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|k| std::env::var(k).ok())
        .find_map(|s| s.split(':').find_map(Language::from_locale))
}

#[cfg(windows)]
fn detect() -> Option<Language> {
    use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
    let mut buffer = [0u16; 85];
    // The returned length includes the trailing NUL.
    let len = unsafe {
        LCIDToLocaleName(
            GetUserDefaultUILanguage() as u32,
            buffer.as_mut_ptr(),
            buffer.len() as i32,
            0,
        )
    };
    (len > 1)
        .then(|| String::from_utf16_lossy(&buffer[..len as usize - 1]))
        .and_then(|tag| Language::from_locale(&tag))
}

pub(crate) fn tr(key: &'static str) -> &'static str {
    Language::current().lookup(key)
}

// Insert values in one pass so braces in file names and server errors are never interpreted.
pub(crate) fn render(
    template: &str,
    named: &[(&str, &dyn std::fmt::Display)],
    args: &[&dyn std::fmt::Display],
) -> String {
    use std::fmt::Write;
    let mut result = String::new();
    let mut args = args.iter();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((key, tail)) = after.split_once('}') else {
            break;
        };
        result.push_str(before);
        let value = if key.is_empty() {
            args.next().copied()
        } else {
            named.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
        };
        if let Some(value) = value {
            let _ = write!(result, "{value}");
        }
        rest = tail;
    }
    result.push_str(rest);
    result
}

macro_rules! msg {
    ($key:literal, [$($name:ident),*] $(,$arg:expr)* $(,)?) => {{
        $crate::desktop::i18n::render($crate::desktop::i18n::tr($key), &[$((stringify!($name), &$name)),*], &[$(&$arg),*])
    }}
}
pub(crate) use msg;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interface_font_supports_language_names_and_labels() {
        use eframe::egui::{Context, FontId};
        let ctx = Context::default();
        crate::desktop::appearance::install_fonts(&ctx);
        let mut characters = std::collections::BTreeSet::new();
        // Non-translated symbols used by controls, shortcuts, meters and headings.
        characters.extend("·’×…›●–\u{2009}→≥—↑↓+©°−✔".chars());
        for key in Language::En.messages().unwrap().keys() {
            characters.extend(key.chars());
        }
        for &lang in Language::ALL {
            characters.extend(lang.name().chars());
            if let Some(messages) = lang.messages() {
                for label in messages.values() {
                    characters.extend(label.chars());
                }
            }
        }
        let _ = ctx.run_ui(Default::default(), |ui| {
            ui.fonts_mut(|fonts| {
                for font in [FontId::proportional(14.), FontId::monospace(14.)] {
                    let missing: String = characters
                        .iter()
                        .copied()
                        .filter(|&c| !c.is_control() && !fonts.has_glyph(&font, c))
                        .collect();
                    assert!(missing.is_empty(), "{font:?} missing {missing:?}");
                }
            });
        });
    }

    #[test]
    fn regional_variants_and_manual_override() {
        for (locale, expected) in [
            ("fr_CA.UTF-8", Language::French),
            ("EN-gb", Language::En),
            ("pt_BR", Language::Pt),
            ("de_AT@euro", Language::De),
            ("no_NO", Language::Nb),
        ] {
            assert_eq!(Language::from_locale(locale), Some(expected));
            assert_eq!(expected.resolved(), expected);
        }
        assert_eq!(Language::from_locale("unknown"), None);
        assert_eq!(
            serde_json::from_str::<Language>(r#""xx""#).unwrap(),
            Language::System
        );
        assert_eq!(Language::En.lookup("Bibliothèque"), "Library");
        assert_eq!(
            render("{total} · {}", &[("total", &3)], &[&"test {total}"]),
            "3 · test {total}"
        );
    }

    #[test]
    fn all_languages_cover_the_same_messages_and_fields() {
        fn fields(s: &str) -> Vec<&str> {
            let mut out: Vec<_> = s
                .split('{')
                .skip(1)
                .map(|v| v.split_once('}').unwrap().0)
                .collect();
            out.sort_unstable();
            out
        }
        let en = Language::En.messages().unwrap();
        assert_eq!(Language::ALL.len(), 20);
        for (index, &lang) in Language::ALL.iter().enumerate() {
            assert_eq!(index, lang as usize);
            assert_eq!(
                serde_json::from_str::<Language>(&serde_json::to_string(&lang).unwrap()).unwrap(),
                lang
            );
            if let Some(dict) = lang.messages() {
                assert_eq!(dict.len(), en.len());
                for key in en.keys() {
                    let value = &dict[key];
                    assert!(!value.trim().is_empty(), "{lang:?} {key}");
                    assert_eq!(fields(key), fields(value), "{lang:?} {key} {value}");
                }
            }
        }
    }
}
