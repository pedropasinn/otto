//! Conversa com o Hyprland pelo `hyprctl`: consultas em JSON e dispatchers em Lua (Hyprland 0.57+).

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::process::Command;

#[derive(Debug, Clone, Deserialize)]
pub struct Monitor {
    pub name: String,
    pub width: i64,
    pub height: i64,
    pub x: i64,
    pub y: i64,
    pub scale: f64,
    #[serde(default)]
    pub transform: i64,
    #[serde(default)]
    pub focused: bool,
}

impl Monitor {
    /// Tamanho em coordenadas lógicas (as do Hyprland e de `grim -s 1`).
    pub fn logico(&self) -> (i64, i64) {
        let w = (self.width as f64 / self.scale).round() as i64;
        let h = (self.height as f64 / self.scale).round() as i64;
        if self.transform % 2 == 1 { (h, w) } else { (w, h) }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Espaco {
    #[serde(default)]
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Janela {
    pub address: String,
    pub class: String,
    #[serde(default)]
    pub pid: i64,
    pub title: String,
    pub at: [i64; 2],
    pub size: [i64; 2],
    pub workspace: Espaco,
    #[serde(default)]
    pub floating: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub mapped: bool,
    #[serde(rename = "focusHistoryID", default)]
    pub foco: i64,
}

fn hyprctl(args: &[&str]) -> Result<String> {
    let out = Command::new("hyprctl")
        .args(args)
        .output()
        .context("não consegui rodar hyprctl")?;
    let texto = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() {
        bail!("hyprctl {:?} falhou: {}", args, texto);
    }
    Ok(texto)
}

pub fn monitores() -> Result<Vec<Monitor>> {
    Ok(serde_json::from_str(&hyprctl(&["-j", "monitors"])?)?)
}

/// Posição do ponteiro, em coordenadas globais.
pub fn cursor() -> Result<(i64, i64)> {
    let v: serde_json::Value = serde_json::from_str(&hyprctl(&["-j", "cursorpos"])?)?;
    Ok((v["x"].as_i64().unwrap_or(0), v["y"].as_i64().unwrap_or(0)))
}

pub fn janelas() -> Result<Vec<Janela>> {
    Ok(serde_json::from_str(&hyprctl(&["-j", "clients"])?)?)
}

pub fn janela_ativa() -> Result<Option<Janela>> {
    let texto = hyprctl(&["-j", "activewindow"])?;
    if texto.is_empty() || texto == "{}" {
        return Ok(None);
    }
    Ok(serde_json::from_str(&texto).ok())
}

pub fn monitor(nome: Option<&str>) -> Result<Monitor> {
    let todos = monitores()?;
    let achado = match nome {
        Some(n) => todos.iter().find(|m| m.name == n),
        None => todos.iter().find(|m| m.focused).or(todos.first()),
    };
    achado
        .cloned()
        .with_context(|| format!("monitor não encontrado: {}", nome.unwrap_or("(em foco)")))
}

/// Executa um dispatcher em Lua, ex.: `hl.dsp.focus({ workspace = "3" })`.
pub fn despachar(lua: &str) -> Result<()> {
    let texto = hyprctl(&["dispatch", lua])?;
    if texto != "ok" {
        bail!("o Hyprland recusou `{lua}`: {texto}");
    }
    Ok(())
}

/// Texto Lua entre aspas, escapado.
pub fn lua_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn escapa_lua() {
        assert_eq!(lua_str(r#"a "b" \c"#), r#""a \"b\" \\c""#);
    }

    #[test]
    fn tamanho_logico_com_escala_e_rotacao() {
        let mut m = Monitor {
            name: "eDP-1".into(),
            width: 1920,
            height: 1080,
            x: 0,
            y: 0,
            scale: 1.5,
            transform: 0,
            focused: true,
        };
        assert_eq!(m.logico(), (1280, 720));
        m.transform = 1;
        assert_eq!(m.logico(), (720, 1280));
    }
}
