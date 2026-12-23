//! Acha aplicativos pelos arquivos .desktop, com nome amigável ("brave", "arquivos").

use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct App {
    pub id: String,
    pub nome: String,
    pub generico: String,
    pub classe: String,
}

fn pastas() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        v.push(PathBuf::from(&home).join(".local/share/applications"));
        v.push(PathBuf::from(&home).join(".local/share/flatpak/exports/share/applications"));
    }
    v.push("/var/lib/flatpak/exports/share/applications".into());
    v.push("/usr/local/share/applications".into());
    v.push("/usr/share/applications".into());
    v
}

/// Minúsculas e sem acento, para comparar o que foi falado com o nome do app.
pub fn normalizar(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' => 'a',
            'é' | 'ê' | 'è' | 'É' | 'Ê' => 'e',
            'í' | 'Í' => 'i',
            'ó' | 'ô' | 'õ' | 'Ó' | 'Ô' | 'Õ' => 'o',
            'ú' | 'ü' | 'Ú' => 'u',
            'ç' | 'Ç' => 'c',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

fn ler(caminho: &std::path::Path) -> Option<App> {
    let texto = std::fs::read_to_string(caminho).ok()?;
    let mut na_secao = false;
    let (mut nome, mut nome_pt, mut generico, mut classe) = (None, None, String::new(), String::new());
    for linha in texto.lines() {
        let linha = linha.trim();
        if linha.starts_with('[') {
            na_secao = linha == "[Desktop Entry]";
            continue;
        }
        if !na_secao {
            continue;
        }
        // Linha em branco ou comentário dentro da seção não invalida o arquivo (o Brave
        // atualizado em 22/12/2026 sumiu da lista por isso).
        let Some((k, v)) = linha.split_once('=') else { continue };
        match k.trim() {
            "Name" => nome = Some(v.trim().to_string()),
            "Name[pt_BR]" | "Name[pt]" => nome_pt = Some(v.trim().to_string()),
            "GenericName" | "GenericName[pt_BR]" => generico = v.trim().to_string(),
            "StartupWMClass" => classe = v.trim().to_string(),
            "NoDisplay" | "Hidden" if v.trim() == "true" => return None,
            "Type" if v.trim() != "Application" => return None,
            _ => {}
        }
    }
    let id = caminho.file_name()?.to_string_lossy().to_string();
    Some(App { nome: nome_pt.or(nome)?, generico, classe, id })
}

pub fn todos() -> Vec<App> {
    let mut vistos = std::collections::HashSet::new();
    let mut apps = Vec::new();
    for pasta in pastas() {
        let Ok(entradas) = std::fs::read_dir(&pasta) else { continue };
        for e in entradas.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "desktop") {
                let id = e.file_name().to_string_lossy().to_string();
                // A primeira pasta tem prioridade, como no XDG.
                if vistos.insert(id) {
                    if let Some(app) = ler(&p) {
                        apps.push(app);
                    }
                }
            }
        }
    }
    apps
}

/// Escolhe o melhor app para o nome pedido: nome exato, depois começo, depois contém.
pub fn procurar<'a>(apps: &'a [App], pedido: &str) -> Option<&'a App> {
    let q = normalizar(pedido.trim());
    if q.is_empty() {
        return None;
    }
    let campos = |a: &App| {
        [
            normalizar(&a.nome),
            normalizar(a.id.trim_end_matches(".desktop")),
            normalizar(&a.generico),
        ]
    };
    let melhor = |teste: &dyn Fn(&str) -> bool| {
        apps.iter()
            .filter(|a| campos(a).iter().any(|c| !c.is_empty() && teste(c)))
            .min_by_key(|a| a.nome.len())
    };
    melhor(&|c| c == q)
        .or_else(|| melhor(&|c| c.starts_with(&q)))
        .or_else(|| melhor(&|c| c.split(|ch: char| !ch.is_alphanumeric()).any(|p| p == q)))
        .or_else(|| melhor(&|c| c.contains(&q)))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn app(id: &str, nome: &str, generico: &str) -> App {
        App { id: id.into(), nome: nome.into(), generico: generico.into(), classe: String::new() }
    }

    #[test]
    fn procura_por_nome_falado() {
        let apps = vec![
            app("brave-browser.desktop", "Brave", "Navegador"),
            app("org.gnome.Nautilus.desktop", "Arquivos", "Gerenciador de arquivos"),
            app("foot.desktop", "Foot", "Terminal"),
            app("dev.zed.Zed.desktop", "Zed", "Editor"),
        ];
        assert_eq!(procurar(&apps, "brave").unwrap().id, "brave-browser.desktop");
        assert_eq!(procurar(&apps, "Arquivos").unwrap().id, "org.gnome.Nautilus.desktop");
        assert_eq!(procurar(&apps, "terminal").unwrap().id, "foot.desktop");
        assert_eq!(procurar(&apps, "navegador").unwrap().id, "brave-browser.desktop");
        assert_eq!(procurar(&apps, "zed").unwrap().id, "dev.zed.Zed.desktop");
        assert!(procurar(&apps, "photoshop").is_none());
    }
}
