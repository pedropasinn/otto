//! Converte atalhos escritos como "ctrl+shift+t" ou "enter" em argumentos do `wtype`.

use anyhow::{Result, bail};

const MODS: &[(&str, &str)] = &[
    ("ctrl", "ctrl"),
    ("control", "ctrl"),
    ("shift", "shift"),
    ("alt", "alt"),
    ("super", "logo"),
    ("logo", "logo"),
    ("win", "logo"),
    ("meta", "logo"),
    ("altgr", "altgr"),
];

/// Nomes amigáveis (inclusive em português) para keysyms do XKB.
const NOMES: &[(&str, &str)] = &[
    ("enter", "Return"),
    ("return", "Return"),
    ("esc", "Escape"),
    ("escape", "Escape"),
    ("tab", "Tab"),
    ("espaco", "space"),
    ("espaço", "space"),
    ("space", "space"),
    ("backspace", "BackSpace"),
    ("apagar", "BackSpace"),
    ("delete", "Delete"),
    ("del", "Delete"),
    ("cima", "Up"),
    ("up", "Up"),
    ("baixo", "Down"),
    ("down", "Down"),
    ("esquerda", "Left"),
    ("left", "Left"),
    ("direita", "Right"),
    ("right", "Right"),
    ("home", "Home"),
    ("inicio", "Home"),
    ("início", "Home"),
    ("end", "End"),
    ("fim", "End"),
    ("pgup", "Prior"),
    ("pageup", "Prior"),
    ("pgdown", "Next"),
    ("pagedown", "Next"),
    ("insert", "Insert"),
    ("menu", "Menu"),
    ("print", "Print"),
];

pub struct Atalho {
    pub mods: Vec<&'static str>,
    pub tecla: String,
}

pub fn interpretar(texto: &str) -> Result<Atalho> {
    let partes: Vec<&str> = texto.split('+').map(str::trim).collect();
    if partes.iter().any(|p| p.is_empty()) {
        bail!("atalho inválido: {texto:?}");
    }
    let (ultima, antes) = partes.split_last().unwrap();
    let mut mods = Vec::new();
    for p in antes {
        let p = p.to_lowercase();
        match MODS.iter().find(|(n, _)| *n == p) {
            Some((_, m)) => mods.push(*m),
            None => bail!("modificador desconhecido {p:?} em {texto:?}"),
        }
    }
    Ok(Atalho { mods, tecla: keysym(ultima)? })
}

fn keysym(nome: &str) -> Result<String> {
    let baixo = nome.to_lowercase();
    if let Some((_, k)) = NOMES.iter().find(|(n, _)| *n == baixo) {
        return Ok((*k).to_string());
    }
    if let Some(n) = baixo.strip_prefix('f').and_then(|r| r.parse::<u8>().ok()) {
        if (1..=24).contains(&n) {
            return Ok(format!("F{n}"));
        }
    }
    if nome.chars().count() == 1 {
        return Ok(baixo);
    }
    // Aceita keysyms do XKB já escritos certos (ex.: "XF86AudioRaiseVolume").
    if nome.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Ok(nome.to_string());
    }
    bail!("tecla desconhecida: {nome:?}")
}

impl Atalho {
    pub fn argumentos_wtype(&self) -> Vec<String> {
        let mut args = Vec::new();
        for m in &self.mods {
            args.push("-M".into());
            args.push((*m).into());
        }
        args.push("-k".into());
        args.push(self.tecla.clone());
        for m in self.mods.iter().rev() {
            args.push("-m".into());
            args.push((*m).into());
        }
        args
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn wt(s: &str) -> String {
        interpretar(s).unwrap().argumentos_wtype().join(" ")
    }

    #[test]
    fn atalhos_comuns() {
        assert_eq!(wt("ctrl+t"), "-M ctrl -k t -m ctrl");
        assert_eq!(wt("Ctrl+Shift+T"), "-M ctrl -M shift -k t -m shift -m ctrl");
        assert_eq!(wt("enter"), "-k Return");
        assert_eq!(wt("super+3"), "-M logo -k 3 -m logo");
        assert_eq!(wt("alt+esquerda"), "-M alt -k Left -m alt");
        assert_eq!(wt("f5"), "-k F5");
        assert_eq!(wt("XF86AudioMute"), "-k XF86AudioMute");
    }

    #[test]
    fn recusa_invalidos() {
        assert!(interpretar("ctrl+").is_err());
        assert!(interpretar("hiper+t").is_err());
        assert!(interpretar("tecla esquisita").is_err());
    }
}
