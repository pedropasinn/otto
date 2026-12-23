//! Installed applications, read from XDG desktop entries, with friendly names
//! for speech ("brave", "terminal", "calculadora").

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::text::{close_keys, phonetic, tokens};

/// How an application is started. The executor picks the field that suits the
/// session: `uwsm-app` with the desktop id on Omarchy, the bare command elsewhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchSpec {
    /// Desktop entry id without the `.desktop` suffix.
    pub desktop_id: Option<String>,
    /// Exec line without field codes (`%U`, `%f`, ...).
    pub command: String,
    /// Omarchy launcher that already knows the user's default (terminal, browser).
    pub omarchy: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    /// Normalized names that select this entry, the display name first.
    pub spoken: Vec<String>,
    /// Lowercase window class hints (StartupWMClass, id, Exec basename).
    pub classes: Vec<String>,
    pub launch: LaunchSpec,
}

#[derive(Clone, Debug, Default)]
pub struct AppCatalog {
    /// Read-only after construction: the search index is built from it.
    pub entries: Vec<AppEntry>,
    index: Vec<Indexed>,
}

/// One spoken name with its words and phonetic keys precomputed.
#[derive(Clone, Debug, Default)]
struct Indexed {
    entry: usize,
    words: Vec<String>,
    keys: Vec<String>,
    joined: String,
}

fn content_words(name: &str) -> Vec<&str> {
    // The grammar drops articles and prepositions; so does the comparison.
    name.split(' ')
        .filter(|w| {
            !w.is_empty() && !matches!(*w, "de" | "do" | "da" | "dos" | "das" | "o" | "a" | "e")
        })
        .collect()
}

/// Omarchy's generic launchers, spoken as roles rather than product names.
fn builtins() -> Vec<AppEntry> {
    let role =
        |id: &str, name: &str, spoken: &[&str], omarchy: &str, direct: &str, classes: &[&str]| {
            AppEntry {
                id: id.into(),
                name: name.into(),
                spoken: spoken.iter().map(|s| (*s).into()).collect(),
                classes: classes.iter().map(|s| (*s).into()).collect(),
                launch: LaunchSpec {
                    desktop_id: None,
                    command: direct.into(),
                    omarchy: Some(omarchy.into()),
                },
            }
        };
    vec![
        role(
            "omarchy-terminal",
            "Terminal",
            &[
                "terminal",
                "terminau",
                "console",
                "linha de comando",
                "shell",
            ],
            "omarchy-launch-terminal",
            "xdg-terminal-exec",
            &[
                "terminal",
                "alacritty",
                "kitty",
                "foot",
                "ghostty",
                "com.mitchellh.ghostty",
            ],
        ),
        role(
            "omarchy-browser",
            "Navegador",
            &["navegador", "browser", "internet", "navegador de internet"],
            "omarchy-launch-browser",
            "xdg-open about:blank",
            &["brave-browser", "chromium", "google-chrome", "firefox"],
        ),
        role(
            "omarchy-editor",
            "Editor",
            &["editor", "editor de texto"],
            "omarchy-launch-editor",
            "xdg-open .",
            &[],
        ),
        role(
            "omarchy-files",
            "Arquivos",
            &[
                "arquivos",
                "gerenciador de arquivos",
                "explorador de arquivos",
                "pastas",
                "pasta",
                "files",
            ],
            "omarchy-launch-files",
            "xdg-open .",
            &["folio", "nautilus", "org.gnome.nautilus"],
        ),
    ]
}

/// Product names as Brazilian speakers say them and as Whisper writes them.
const ALIASES: &[(&str, &[&str])] = &[
    (
        "brave-browser",
        &["brave", "breive", "breiv", "brevi", "brave browser"],
    ),
    (
        "google-chrome",
        &["chrome", "crome", "cromi", "google chrome", "croma"],
    ),
    ("chromium", &["chromium", "cromium"]),
    ("firefox", &["firefox", "faiafox", "faiarfox", "fire fox"]),
    ("dev.zed.Zed", &["zed", "zedi", "ze", "zede"]),
    ("zed", &["zed", "zedi", "ze", "zede"]),
    ("code", &["vscode", "vs code", "visual studio code", "code"]),
    ("Spotify", &["spotify", "spotifai", "espotifai", "spotfy"]),
    ("spotify", &["spotify", "spotifai", "espotifai", "spotfy"]),
    (
        "WhatsApp",
        &["whatsapp", "whats", "zap", "zapzap", "uatsap", "wats"],
    ),
    ("YouTube", &["youtube", "iutubi", "yutube", "you tube"]),
    ("obsidian", &["obsidian", "obsidiam", "obsidiana"]),
    ("Discord", &["discord", "discordi"]),
    (
        "com.anthropic.Claude",
        &["claude", "clode", "claudi", "cloud"],
    ),
    ("ChatGPT", &["chatgpt", "chat gpt", "chat gepeto", "gpt"]),
    ("chatgpt", &["chatgpt", "chat gpt", "chat gepeto", "gpt"]),
    ("omacalc", &["calculadora", "calculator"]),
    ("mpv", &["mpv", "player de video"]),
    ("org.gnome.Papers", &["pdf", "leitor de pdf", "papers"]),
    (
        "libreoffice-writer",
        &["writer", "word", "processador de texto"],
    ),
    ("libreoffice-calc", &["planilha", "excel"]),
    (
        "libreoffice-impress",
        &["impress", "powerpoint", "apresentacao"],
    ),
    (
        "btop",
        &["btop", "monitor do sistema", "gerenciador de tarefas"],
    ),
    ("signal", &["signal", "signau"]),
    ("Zoom", &["zoom", "zum"]),
];

fn strip_field_codes(exec: &str) -> String {
    let mut out = Vec::new();
    for part in exec.split_whitespace() {
        if part.len() == 2 && part.starts_with('%') {
            continue;
        }
        out.push(part);
    }
    out.join(" ")
}

fn exec_basename(exec: &str) -> Option<String> {
    let first = exec
        .split_whitespace()
        .find(|p| !p.contains('=') && *p != "env")?;
    Some(
        Path::new(first.trim_matches('"'))
            .file_name()?
            .to_string_lossy()
            .to_lowercase(),
    )
}

/// Parse one desktop entry. Hidden, NoDisplay and non-Application entries are skipped.
pub fn parse_desktop_entry(id: &str, body: &str) -> Option<AppEntry> {
    let mut in_main = false;
    let mut fields: HashMap<&str, &str> = HashMap::new();
    for line in body.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            fields.entry(key.trim()).or_insert(value.trim());
        }
    }
    if fields.get("Type").is_some_and(|t| *t != "Application")
        || fields.get("NoDisplay") == Some(&"true")
        || fields.get("Hidden") == Some(&"true")
    {
        return None;
    }
    let exec = fields.get("Exec")?;
    let name = fields.get("Name")?.to_string();
    let mut spoken = Vec::new();
    let mut add = |value: &str| {
        let norm = tokens(value).join(" ");
        if !norm.is_empty() && !spoken.contains(&norm) {
            spoken.push(norm);
        }
    };
    for key in ["Name[pt_BR]", "Name[pt]", "Name"] {
        if let Some(v) = fields.get(key) {
            add(v);
        }
    }
    for key in ["GenericName[pt_BR]", "GenericName[pt]"] {
        if let Some(v) = fields.get(key) {
            add(v);
        }
    }
    for (alias_id, names) in ALIASES {
        if alias_id.eq_ignore_ascii_case(id) {
            for n in *names {
                add(n);
            }
        }
    }
    let mut classes = vec![id.to_lowercase()];
    if let Some(class) = fields.get("StartupWMClass") {
        classes.push(class.to_lowercase());
    }
    if let Some(base) = exec_basename(exec) {
        classes.push(base);
    }
    classes.dedup();
    Some(AppEntry {
        id: id.into(),
        name,
        spoken,
        classes,
        launch: LaunchSpec {
            desktop_id: Some(id.into()),
            command: strip_field_codes(exec),
            omarchy: None,
        },
    })
}

impl AppCatalog {
    /// Built-in roles plus every visible desktop entry, user entries first so
    /// they shadow system ones with the same id.
    pub fn load() -> Self {
        let mut dirs: Vec<PathBuf> = Vec::new();
        let home = std::env::var_os("HOME").map(PathBuf::from);
        match std::env::var_os("XDG_DATA_HOME") {
            Some(d) => dirs.push(PathBuf::from(d).join("applications")),
            None => {
                if let Some(h) = &home {
                    dirs.push(h.join(".local/share/applications"));
                }
            }
        }
        let system =
            std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
        for d in system.split(':').filter(|d| !d.is_empty()) {
            dirs.push(PathBuf::from(d).join("applications"));
        }
        Self::from_dirs(&dirs)
    }

    pub fn from_dirs(dirs: &[PathBuf]) -> Self {
        let mut catalog = Self {
            entries: builtins(),
            index: Vec::new(),
        };
        let mut seen: Vec<String> = catalog.entries.iter().map(|e| e.id.clone()).collect();
        for dir in dirs {
            let Ok(read) = std::fs::read_dir(dir) else {
                continue;
            };
            let mut files: Vec<_> = read.flatten().map(|e| e.path()).collect();
            files.sort();
            for path in files {
                let Some(file) = path.file_name().and_then(|f| f.to_str()) else {
                    continue;
                };
                let Some(id) = file.strip_suffix(".desktop") else {
                    continue;
                };
                if seen.iter().any(|s| s == id) {
                    continue;
                }
                seen.push(id.into());
                let Ok(body) = std::fs::read_to_string(&path) else {
                    continue;
                };
                if let Some(entry) = parse_desktop_entry(id, &body) {
                    catalog.entries.push(entry);
                }
            }
        }
        catalog.reindex();
        catalog
    }

    pub fn from_entries(entries: Vec<AppEntry>) -> Self {
        let mut catalog = Self {
            entries: builtins(),
            index: Vec::new(),
        };
        catalog.entries.extend(entries);
        catalog.reindex();
        catalog
    }

    fn reindex(&mut self) {
        self.index = self
            .entries
            .iter()
            .enumerate()
            .flat_map(|(entry, e)| {
                e.spoken.iter().map(move |name| {
                    let words: Vec<String> =
                        content_words(name).into_iter().map(str::to_owned).collect();
                    Indexed {
                        entry,
                        keys: words.iter().map(|w| phonetic(w)).collect(),
                        joined: words.concat(),
                        words,
                    }
                })
            })
            .collect();
    }

    /// Best entry for a spoken name. Exact names beat phonetic ones, and a
    /// tie between different apps is no answer: the model decides.
    pub fn find(&self, spoken: &str) -> Option<&AppEntry> {
        let spoken = spoken.trim();
        if spoken.is_empty() {
            return None;
        }
        let words = content_words(spoken);
        let keys: Vec<String> = words.iter().map(|w| phonetic(w)).collect();
        let joined = words.concat();
        let mut scores = vec![0u8; self.entries.len()];
        for indexed in &self.index {
            let s = score(&words, &keys, &joined, indexed);
            scores[indexed.entry] = scores[indexed.entry].max(s);
        }
        let mut best: Option<(u8, &AppEntry)> = None;
        let mut tie = false;
        for (entry, &score) in self.entries.iter().zip(&scores) {
            if score == 0 {
                continue;
            }
            match best {
                Some((s, e)) if s == score && e.id != entry.id => {
                    // Same app under two ids (Spotify and spotify) is not a tie.
                    tie = !same_app(e, entry);
                }
                Some((s, _)) if s >= score => {}
                _ => {
                    best = Some((score, entry));
                    tie = false;
                }
            }
        }
        if tie { None } else { best.map(|(_, e)| e) }
    }
}

fn same_app(a: &AppEntry, b: &AppEntry) -> bool {
    a.name.eq_ignore_ascii_case(&b.name)
}

/// 4 exact, 3 phonetically close word by word or the same letters without
/// spaces ("vs code" for "vscode").
fn score(words: &[&str], keys: &[String], joined: &str, name: &Indexed) -> u8 {
    if words.len() == name.words.len() && words.iter().zip(&name.words).all(|(a, b)| a == b) {
        return 4;
    }
    if words.len() == name.words.len()
        && words
            .iter()
            .zip(&name.words)
            .all(|(a, b)| a.len() > 3 || a == b)
        && keys.iter().zip(&name.keys).all(|(a, b)| close_keys(a, b))
    {
        return 3;
    }
    if joined.len() >= 4 && joined == name.joined {
        return 3;
    }
    0
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const BRAVE: &str = "[Desktop Entry]\nVersion=1.0\nName=Brave\nGenericName=Web Browser\nGenericName[pt_BR]=Navegador web\nExec=/usr/bin/brave %U\nStartupWMClass=brave-browser\nType=Application\n[Desktop Action new-window]\nName=New Window\nExec=/usr/bin/brave\n";

    pub(crate) fn sample() -> AppCatalog {
        let mut entries = vec![parse_desktop_entry("brave-browser", BRAVE).unwrap()];
        for (id, body) in [
            (
                "dev.zed.Zed",
                "[Desktop Entry]\nName=Zed\nExec=zeditor %U\nStartupWMClass=dev.zed.Zed\nType=Application\n",
            ),
            (
                "obsidian",
                "[Desktop Entry]\nName=Obsidian\nExec=obsidian %u\nType=Application\n",
            ),
            (
                "Spotify",
                "[Desktop Entry]\nName=Spotify\nExec=omarchy-launch-spotify\nType=Application\n",
            ),
            (
                "omacalc",
                "[Desktop Entry]\nName=Calculator\nName[pt_BR]=Calculadora\nExec=omacalc\nType=Application\n",
            ),
            (
                "foot",
                "[Desktop Entry]\nName=Foot\nExec=foot\nType=Application\n",
            ),
            (
                "hidden",
                "[Desktop Entry]\nName=Hidden\nExec=x\nNoDisplay=true\n",
            ),
            (
                "YouTube",
                "[Desktop Entry]\nName=YouTube\nExec=omarchy-launch-webapp https://youtube.com/\nType=Application\n",
            ),
            (
                "libreoffice-writer",
                "[Desktop Entry]\nName=LibreOffice Writer\nExec=libreoffice --writer %U\nType=Application\n",
            ),
            (
                "libreoffice-calc",
                "[Desktop Entry]\nName=LibreOffice Calc\nExec=libreoffice --calc %U\nType=Application\n",
            ),
        ] {
            if let Some(e) = parse_desktop_entry(id, body) {
                entries.push(e);
            }
        }
        AppCatalog::from_entries(entries)
    }

    #[test]
    fn parses_names_classes_and_exec() {
        let brave = parse_desktop_entry("brave-browser", BRAVE).unwrap();
        assert_eq!(brave.name, "Brave");
        assert_eq!(brave.launch.command, "/usr/bin/brave");
        assert!(brave.spoken.contains(&"brave".into()));
        assert!(brave.spoken.contains(&"navegador web".into()));
        assert!(brave.classes.contains(&"brave-browser".into()));
        assert!(
            parse_desktop_entry(
                "hidden",
                "[Desktop Entry]\nName=H\nExec=x\nNoDisplay=true\n"
            )
            .is_none()
        );
    }

    #[test]
    fn finds_apps_by_spoken_name_and_slips() {
        let c = sample();
        for (spoken, id) in [
            ("brave", "brave-browser"),
            ("breive", "brave-browser"),
            ("zed", "dev.zed.Zed"),
            ("obsidian", "obsidian"),
            ("obsidiam", "obsidian"),
            ("spotifai", "Spotify"),
            ("calculadora", "omacalc"),
            ("terminal", "omarchy-terminal"),
            ("navegador", "omarchy-browser"),
            ("gerenciador de arquivos", "omarchy-files"),
            ("youtube", "YouTube"),
            ("planilha", "libreoffice-calc"),
            ("libreoffice writer", "libreoffice-writer"),
        ] {
            assert_eq!(c.find(spoken).map(|e| e.id.as_str()), Some(id), "{spoken}");
        }
        assert!(c.find("photoshop").is_none());
        assert!(c.find("").is_none());
    }
}
