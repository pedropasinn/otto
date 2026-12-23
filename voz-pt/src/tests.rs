use std::time::{Duration, Instant};

use crate::commands::Desktop;

use crate::apps::tests::sample;
use crate::grammar::{
    AgentCmd, Amount, BrowserCmd as B, Command as C, Context, Direction, EditCmd as E,
    SystemCmd as S, WindowHint, WorkspaceTarget as W, parse,
};
use crate::*;

fn ctx_with<'a>(apps: &'a AppCatalog, windows: &'a [WindowHint], browser: bool) -> Context<'a> {
    Context {
        apps: Some(apps),
        windows,
        browser_focused: browser,
    }
}

fn p(text: &str) -> Option<C> {
    let apps = sample();
    parse(text, &ctx_with(&apps, &[], false))
}

fn label(cmd: &Option<C>) -> Option<String> {
    match cmd {
        Some(C::OpenApp { app, new_window }) => {
            Some(format!("open {} new={new_window}", app.label))
        }
        Some(C::FocusApp(app)) => Some(format!("focus {}", app.label)),
        _ => None,
    }
}

#[test]
fn workspaces() {
    for (text, n) in [
        ("área três", 3),
        ("Área 3.", 3),
        ("vai pra área dois", 2),
        ("vai para a área de trabalho cinco", 5),
        ("muda pra área um", 1),
        ("área de trabalho número quatro", 4),
        ("workspace 7", 7),
        ("aria três", 3),
        ("ária treis", 3),
        ("troca pra área dez", 10),
        ("terceira área", 3),
        ("vai pra segunda área", 2),
        ("ok, área seis por favor", 6),
    ] {
        assert_eq!(p(text), Some(C::Workspace(W::Number(n))), "{text}");
    }
    assert_eq!(p("próxima área"), Some(C::Workspace(W::Next)));
    assert_eq!(p("vai pra área seguinte"), Some(C::Workspace(W::Next)));
    assert_eq!(p("área anterior"), Some(C::Workspace(W::Previous)));
    assert_eq!(p("volta pra área anterior"), Some(C::Workspace(W::Last)));
    assert_eq!(p("área onze"), None);
    assert_eq!(p("área"), None);
    for (text, n, follow) in [
        ("manda pra área dois", 2, true),
        ("manda a janela pra área três", 3, true),
        ("move isso para a área 4", 4, true),
        ("leva pra área cinco", 5, true),
        ("joga na área um", 1, true),
        ("manda pra dois", 2, true),
        ("manda pra área dois sem ir", 2, false),
        ("manda pra área três em silêncio", 3, false),
    ] {
        assert_eq!(
            p(text),
            Some(C::MoveToWorkspace { number: n, follow }),
            "{text}"
        );
    }
}

#[test]
fn apps_open_and_focus() {
    let apps = sample();
    let windows = [WindowHint {
        class: "org.mozilla.Thunderbird".into(),
        title: "Inbox".into(),
    }];
    let ctx = ctx_with(&apps, &windows, false);
    let l = |t: &str| label(&parse(t, &ctx));
    for (text, expected) in [
        ("abre o Brave", "open Brave new=false"),
        ("Abre o brave.", "open Brave new=false"),
        ("abra o breive", "open Brave new=false"),
        ("abre o terminal", "open Terminal new=false"),
        ("abrir o navegador", "open Navegador new=false"),
        ("abre a calculadora", "open Calculator new=false"),
        ("abre o obsidian", "open Obsidian new=false"),
        ("inicia o spotify", "open Spotify new=false"),
        ("executa o zed", "open Zed new=false"),
        ("abre o gerenciador de arquivos", "open Arquivos new=false"),
        ("abre outro terminal", "open Terminal new=true"),
        ("abre uma nova janela do brave", "open Brave new=true"),
        ("vai pro Zed", "focus Zed"),
        ("vai pro zed", "focus Zed"),
        ("muda pro brave", "focus Brave"),
        ("troca pro terminal", "focus Terminal"),
        ("foca no obsidian", "focus Obsidian"),
        ("mostra o spotify", "focus Spotify"),
        ("volta pro brave", "focus Brave"),
        ("vai pro thunderbird", "focus org.mozilla.Thunderbird"),
        ("vai pro youtube", "focus YouTube"),
    ] {
        assert_eq!(l(text).as_deref(), Some(expected), "{text}");
    }
    assert_eq!(parse("abre o photoshop", &ctx), None);
    assert_eq!(parse("vai pro photoshop", &ctx), None);
    assert_eq!(parse("abre", &ctx), None);
}

#[test]
fn windows() {
    for (text, cmd) in [
        ("fecha a janela", C::CloseWindow),
        ("fecha essa janela", C::CloseWindow),
        ("fecha isso", C::CloseWindow),
        ("fexa a janela", C::CloseWindow),
        ("fechar janela", C::CloseWindow),
        ("pode fechar", C::CloseWindow),
        ("tela cheia", C::Fullscreen),
        ("Tela cheia!", C::Fullscreen),
        ("coloca em tela cheia", C::Fullscreen),
        ("sai da tela cheia", C::Fullscreen),
        ("tela xeia", C::Fullscreen),
        ("maximiza", C::Maximize),
        ("maximiza a janela", C::Maximize),
        ("flutuar", C::ToggleFloating),
        ("flutua", C::ToggleFloating),
        ("deixa a janela flutuante", C::ToggleFloating),
        ("janela flutuante", C::ToggleFloating),
        ("solta a janela", C::ToggleFloating),
        ("minimiza", C::Minimize),
        ("próxima janela", C::CycleWindow { next: true }),
        ("vai pra próxima janela", C::CycleWindow { next: true }),
        ("outra janela", C::CycleWindow { next: true }),
        ("janela anterior", C::CycleWindow { next: false }),
        ("janela da esquerda", C::FocusDirection(Direction::Left)),
        (
            "vai pra janela da direita",
            C::FocusDirection(Direction::Right),
        ),
        ("vai pra esquerda", C::FocusDirection(Direction::Left)),
    ] {
        assert_eq!(p(text), Some(cmd), "{text}");
    }
    assert_eq!(p("fecha o brave"), None);
    assert_eq!(p("não fecha a janela"), None);
    assert_eq!(p("nunca fecha a janela"), None);
}

#[test]
fn browser() {
    for (text, cmd) in [
        ("nova aba", B::NewTab),
        ("abre uma nova aba", B::NewTab),
        ("abre nova aba", B::NewTab),
        ("abre uma aba", B::NewTab),
        ("nova guia", B::NewTab),
        ("nova ava", B::NewTab),
        ("fecha a aba", B::CloseTab),
        ("fechar aba", B::CloseTab),
        ("fecha a guia", B::CloseTab),
        ("reabre a aba", B::ReopenTab),
        ("próxima aba", B::NextTab),
        ("vai pra próxima aba", B::NextTab),
        ("aba seguinte", B::NextTab),
        ("aba anterior", B::PreviousTab),
        ("aba três", B::Tab(3)),
        ("vai pra aba dois", B::Tab(2)),
        ("primeira aba", B::Tab(1)),
        ("última aba", B::LastTab),
        ("volta", B::Back),
        ("volte", B::Back),
        ("voltar", B::Back),
        ("volta a página", B::Back),
        ("volta uma página", B::Back),
        ("avança", B::Forward),
        ("avansa", B::Forward),
        ("avançar página", B::Forward),
        ("recarrega", B::Reload),
        ("recarrega a página", B::Reload),
        ("atualiza a página", B::Reload),
        ("recarega", B::Reload),
        ("barra de endereço", B::AddressBar),
        ("procura na página", B::Find(None)),
        ("procura gatos na página", B::Find(Some("gatos".into()))),
        ("aumenta o zoom", B::ZoomIn),
        ("diminui o zoom", B::ZoomOut),
        ("mais zoom", B::ZoomIn),
        ("zoom normal", B::ZoomReset),
        ("copia o link", B::CopyAddress),
    ] {
        assert_eq!(p(text), Some(C::Browser(cmd)), "{text}");
    }
    assert_eq!(p("procura no meu drive o arquivo da avaliação psicológica"), None);
    assert_eq!(p("procura gatos"), None);
    assert_eq!(p("atualiza o sistema"), None);
}

#[test]
fn sites() {
    for (text, url) in [
        ("vai para youtube.com", "https://youtube.com"),
        ("vai pra g1 ponto globo ponto com", "https://g1.globo.com"),
        ("abre o site uol ponto com ponto br", "https://uol.com.br"),
        (
            "entra no github.com/lymvista",
            "https://github.com/lymvista",
        ),
        ("abre o site do github", "https://github.com/"),
        ("vai pro gmail", "https://mail.google.com/"),
        ("vai para www.wikipedia.org", "https://www.wikipedia.org"),
    ] {
        assert_eq!(p(text), Some(C::OpenSite(url.into())), "{text}");
    }
    // With a browser in front, a known site name navigates instead of opening the web app.
    let apps = sample();
    let ctx = ctx_with(&apps, &[], true);
    assert_eq!(
        parse("vai pro youtube", &ctx),
        Some(C::OpenSite("https://youtube.com/".into()))
    );
    assert_eq!(p("vai para exemplo"), None);
    // Whatever is heard, a URL only ever holds host and path characters.
    for text in [
        "vai para rm -rf ponto com",
        "abre o site x;rm ponto com",
        "vai pra a$b ponto com",
    ] {
        if let Some(C::OpenSite(url)) = p(text) {
            let rest = url.strip_prefix("https://").unwrap();
            assert!(
                rest.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~/".contains(&b)),
                "{url}"
            );
        }
    }
}

#[test]
fn scrolling() {
    for (text, up, amount) in [
        ("rola para baixo", false, Amount::Normal),
        ("Rola pra baixo.", false, Amount::Normal),
        ("role para baixo", false, Amount::Normal),
        ("rolar pra baixo", false, Amount::Normal),
        ("rolha para baixo", false, Amount::Normal),
        ("rola para cima", true, Amount::Normal),
        ("rola um pouco pra baixo", false, Amount::Little),
        ("rola um pouquinho pra cima", true, Amount::Little),
        ("rola bastante pra baixo", false, Amount::Lot),
        ("rola três vezes pra baixo", false, Amount::Times(3)),
        ("desce", false, Amount::Normal),
        ("desce a página", false, Amount::Normal),
        ("sobe", true, Amount::Normal),
        ("sobe um pouco", true, Amount::Little),
        ("desce muito", false, Amount::Lot),
        ("vai pra baixo", false, Amount::Normal),
        ("desloca para baixo", false, Amount::Normal),
    ] {
        assert_eq!(p(text), Some(C::Scroll { up, amount }), "{text}");
    }
    for (text, top) in [
        ("topo", true),
        ("vai pro topo", true),
        ("volta pro topo", true),
        ("vai pro início da página", true),
        ("sobe tudo", true),
        ("fim", false),
        ("vai pro fim", false),
        ("final da página", false),
        ("desce tudo", false),
        ("rola até o fim", false),
    ] {
        assert_eq!(p(text), Some(C::ScrollEdge { top }), "{text}");
    }
    assert_eq!(p("página abaixo"), Some(C::Page { up: false }));
    assert_eq!(p("página acima"), Some(C::Page { up: true }));
    for text in ["mais um pouco", "mais", "um pouco mais", "rola mais"] {
        assert_eq!(p(text), Some(C::ScrollMore), "{text}");
    }
    assert_eq!(p("de novo"), Some(C::Repeat));
    assert_eq!(p("rola"), None);
    assert_eq!(p("rola o documento até a seção de métodos"), None);
}

#[test]
fn editing_and_typing() {
    for (text, cmd) in [
        ("copia", E::Copy),
        ("copia isso", E::Copy),
        ("copiar", E::Copy),
        ("cola", E::Paste),
        ("cole aqui", E::Paste),
        ("recorta", E::Cut),
        ("desfaz", E::Undo),
        ("desfazer", E::Undo),
        ("desfaça", E::Undo),
        ("refaz", E::Redo),
        ("seleciona tudo", E::SelectAll),
        ("selecionar tudo", E::SelectAll),
        ("copia tudo", E::CopyAll),
        ("apaga a palavra", E::DeleteWord),
        ("apaga a última palavra", E::DeleteWord),
        ("apaga a linha", E::DeleteLine),
        ("apaga", E::Delete),
        ("apaga tudo", E::DeleteAll),
        ("salva", E::Save),
        ("salvar o arquivo", E::Save),
    ] {
        assert_eq!(p(text), Some(C::Edit(cmd)), "{text}");
    }
    assert_eq!(p("digita Olá, mundo!"), Some(C::Type("Olá, mundo!".into())));
    assert_eq!(
        p("escreve: reunião às 15h"),
        Some(C::Type("reunião às 15h".into()))
    );
    assert_eq!(p("cola o texto do email na planilha"), None);
}

#[test]
fn keys() {
    let k = |chord: &[&str], times: u8| {
        Some(C::Press {
            chord: chord.iter().map(|s| (*s).to_owned()).collect(),
            times,
        })
    };
    for (text, chord, times) in [
        ("aperta enter", &["Return"][..], 1),
        ("aperte o enter", &["Return"], 1),
        ("enter", &["Return"], 1),
        ("dá um enter", &["Return"], 1),
        ("esc", &["Escape"], 1),
        ("aperta esc", &["Escape"], 1),
        ("aperta escape", &["Escape"], 1),
        ("tab", &["Tab"], 1),
        ("aperta tab", &["Tab"], 1),
        ("aperta tab duas vezes", &["Tab"], 2),
        ("aperta espaço", &["space"], 1),
        ("aperta a seta para baixo", &["Down"], 1),
        ("seta pra cima", &["Up"], 1),
        ("seta esquerda três vezes", &["Left"], 3),
        ("aperta control c", &["ctrl", "c"], 1),
        ("control shift t", &["ctrl", "shift", "t"], 1),
        ("aperta control a", &["ctrl", "a"], 1),
        ("aperta alt f4", &["alt", "F4"], 1),
        ("aperta f5", &["F5"], 1),
        ("aperta efe cinco", &["F5"], 1),
        ("pressiona delete", &["Delete"], 1),
        ("aperta backspace", &["BackSpace"], 1),
        ("aperta home", &["Home"], 1),
        ("aperta page down", &["Next"], 1),
    ] {
        assert_eq!(p(text), k(chord, times), "{text}");
    }
    assert_eq!(p("aperta c"), None);
    assert_eq!(p("aperta o botão azul"), None);
}

#[test]
fn system() {
    for (text, cmd) in [
        ("aumenta o volume", S::VolumeUp),
        ("sobe o volume", S::VolumeUp),
        ("volume mais alto", S::VolumeUp),
        ("mais volume", S::VolumeUp),
        ("abaixa o volume", S::VolumeDown),
        ("diminui o som", S::VolumeDown),
        ("baixa o volume", S::VolumeDown),
        ("volume mais baixo", S::VolumeDown),
        ("muta", S::Mute),
        ("silencia", S::Mute),
        ("tira o som", S::Mute),
        ("mudo", S::Mute),
        ("volume cinquenta", S::VolumeSet(50)),
        ("volume trinta e cinco", S::VolumeSet(35)),
        ("volume 80", S::VolumeSet(80)),
        ("aumenta o brilho", S::BrightnessUp),
        ("diminui o brilho", S::BrightnessDown),
        ("abaixa o brilho da tela", S::BrightnessDown),
        ("brilho cem", S::BrightnessSet(100)),
        ("tira um print", S::Screenshot),
        ("tira print da tela", S::Screenshot),
        ("captura de tela", S::Screenshot),
        ("faz um print", S::Screenshot),
        ("print", S::Screenshot),
        ("trava a tela", S::Lock),
        ("bloqueia o computador", S::Lock),
        ("trava o computador", S::Lock),
        ("modo noturno", S::NightLight),
        ("não perturbe", S::DoNotDisturb),
        ("modo não perturbe", S::DoNotDisturb),
    ] {
        assert_eq!(p(text), Some(C::System(cmd)), "{text}");
    }
    assert_eq!(p("volume duzentos"), None);
}

#[test]
fn agent_control() {
    for text in [
        "para",
        "Para!",
        "pare",
        "chega",
        "para tudo",
        "stop",
        "cancela tudo",
        "pausa",
    ] {
        assert_eq!(p(text), Some(C::Agent(AgentCmd::Stop)), "{text}");
    }
    for text in [
        "sim", "Sim.", "confirma", "confirmo", "pode", "pode sim", "isso", "ok", "beleza",
    ] {
        assert_eq!(p(text), Some(C::Agent(AgentCmd::Yes)), "{text}");
    }
    for text in [
        "não",
        "Não.",
        "cancela",
        "cancelar",
        "deixa pra lá",
        "esquece",
        "negativo",
    ] {
        assert_eq!(p(text), Some(C::Agent(AgentCmd::No)), "{text}");
    }
}

#[test]
fn falls_through_to_the_model() {
    for text in [
        "",
        "   ",
        "...",
        "abre o brave e vai pro youtube",
        "copia e cola",
        "fecha a janela depois abre o terminal",
        "clica no botão enviar",
        "qual é a previsão do tempo amanhã",
        "responde o email do joão dizendo que eu chego às três",
        "me explica o que tem nessa tela",
        "procura no google por receitas de bolo de cenoura com cobertura de chocolate e manda pro joão",
        "para de usar o mouse e me fala o que você vê",
        "vai",
    ] {
        let parsed = p(text);
        assert!(
            parsed.is_none() || matches!(parsed, Some(C::Agent(_))),
            "{text:?} -> {parsed:?}"
        );
    }
    assert_eq!(p("clica no botão enviar"), None);
    assert_eq!(p("qual é a previsão do tempo amanhã"), None);
}

// ---- plans and command lines ---------------------------------------------

fn voz() -> Voz {
    Voz::new(sample(), Executor { uwsm: true })
}

fn plan_of(text: &str) -> Plan {
    match voz().route(text, &Desktop::default()) {
        Routed::Run(plan) => plan,
        other => panic!("{text}: {other:?}"),
    }
}

/// Primary command lines, as a shell would show them.
fn lines(text: &str, desktop: &Desktop, uwsm: bool) -> Vec<String> {
    Executor { uwsm }
        .commands(&plan_of(text), desktop)
        .unwrap()
        .iter()
        .map(Cmd::display)
        .collect()
}

fn client(class: &str, address: &str, history: i64) -> Client {
    Client {
        address: address.into(),
        class: class.into(),
        initial_class: class.into(),
        title: class.into(),
        at: (100, 50),
        size: (800, 600),
        focus_history_id: history,
        ..Client::default()
    }
}

#[test]
fn plans_map_to_command_lines() {
    let cases: &[(&str, &[&str])] = &[
        (
            "área três",
            &[
                r#"hyprctl dispatch 'o and o.workspaces and o.workspaces.focus(3) or hl.dsp.focus({ workspace = "3" })'"#,
            ],
        ),
        (
            "manda pra área dois",
            &[
                r#"hyprctl dispatch 'o and o.workspaces and o.workspaces.move_window(2) or hl.dsp.window.move({ workspace = "2" })'"#,
            ],
        ),
        ("fecha a aba", &["wtype -M ctrl -k w -m ctrl"]),
        (
            "tela cheia",
            &[r#"hyprctl dispatch 'hl.dsp.window.fullscreen({ mode = "fullscreen" })'"#],
        ),
        (
            "flutuar",
            &[r#"hyprctl dispatch 'hl.dsp.window.float({ action = "toggle" })'"#],
        ),
        (
            "próxima janela",
            &[
                "hyprctl dispatch 'hl.dsp.window.cycle_next()'",
                "hyprctl dispatch 'hl.dsp.window.bring_to_top()'",
            ],
        ),
        ("nova aba", &["wtype -M ctrl -k t -m ctrl"]),
        ("volta", &["wtype -M alt -k Left -m alt"]),
        ("recarrega", &["wtype -M ctrl -k r -m ctrl"]),
        ("próxima aba", &["wtype -M ctrl -k Tab -m ctrl"]),
        (
            "aba anterior",
            &["wtype -M ctrl -M shift -k Tab -m shift -m ctrl"],
        ),
        ("aumenta o zoom", &["wtype -M ctrl -k equal -m ctrl"]),
        ("seleciona tudo", &["wtype -M ctrl -k a -m ctrl"]),
        ("apaga a palavra", &["wtype -M ctrl -k BackSpace -m ctrl"]),
        ("desfaz", &["wtype -M ctrl -k z -m ctrl"]),
        ("esc", &["wtype -k Escape"]),
        ("página abaixo", &["wtype -k Next"]),
        ("aperta super a", &["wtype -M logo -k a -m logo"]),
        ("rola para baixo", &["wlrctl pointer scroll 180 0"]),
        ("rola um pouco pra cima", &["wlrctl pointer scroll -60 0"]),
        ("topo", &["wtype -M ctrl -k Home -m ctrl"]),
        (
            "aumenta o volume",
            &["hyprctl dispatch 'hl.dsp.exec_cmd([[omarchy-audio-output-volume raise]])'"],
        ),
        (
            "tira um print",
            &["hyprctl dispatch 'hl.dsp.exec_cmd([[omarchy-capture-screenshot fullscreen]])'"],
        ),
        (
            "trava a tela",
            &["hyprctl dispatch 'hl.dsp.exec_cmd([[omarchy-system-lock]])'"],
        ),
        (
            "abre o terminal",
            &["hyprctl dispatch 'hl.dsp.exec_cmd([[omarchy-launch-terminal]])'"],
        ),
        (
            "abre o brave",
            &[
                r#"hyprctl dispatch 'hl.dsp.exec_cmd([[uwsm-app -- '\''brave-browser.desktop'\'']])'"#,
            ],
        ),
        ("digita olá", &["wtype -- 'olá'"]),
    ];
    for (text, expected) in cases {
        assert_eq!(lines(text, &Desktop::default(), true), *expected, "{text}");
    }
}

#[test]
fn every_dispatch_has_a_classic_fallback() {
    let cmds = Executor { uwsm: false }
        .commands(&plan_of("área três"), &Desktop::default())
        .unwrap();
    assert_eq!(
        cmds[0].fallback.as_deref(),
        Some(
            &[
                "hyprctl".into(),
                "dispatch".into(),
                "workspace".into(),
                "3".into()
            ][..]
        )
    );
    let cmds = Executor { uwsm: false }
        .commands(&plan_of("abre o obsidian"), &Desktop::default())
        .unwrap();
    assert_eq!(cmds[0].argv[2], "hl.dsp.exec_cmd([[obsidian]])");
    assert_eq!(
        cmds[0].fallback.as_deref(),
        Some(
            &[
                "hyprctl".into(),
                "dispatch".into(),
                "exec".into(),
                "obsidian".into()
            ][..]
        )
    );
    let mut voz = voz();
    assert!(matches!(
        voz.route("fecha a janela", &Desktop::default()),
        Routed::Confirm { .. }
    ));
    let Routed::Confirmed(plan) = voz.route("sim", &Desktop::default()) else {
        panic!()
    };
    let cmds = voz.commands(&plan, &Desktop::default()).unwrap();
    assert_eq!(
        cmds[0].argv,
        ["hyprctl", "dispatch", "hl.dsp.window.close()"]
    );
    assert_eq!(
        cmds[0].fallback.as_deref(),
        Some(&["hyprctl".into(), "dispatch".into(), "killactive".into()][..])
    );
}

#[test]
fn focus_prefers_the_most_recent_window_and_launches_when_missing() {
    let desktop = Desktop {
        clients: vec![
            client("brave-browser", "0xa", 3),
            client("dev.zed.Zed", "0xb", 2),
            client("dev.zed.Zed", "0xc", 1),
        ],
        active: None,
    };
    assert_eq!(
        lines("vai pro zed", &desktop, true),
        [r#"hyprctl dispatch 'hl.dsp.focus({ window = "address:0xc" })'"#]
    );
    assert_eq!(
        lines("abre o brave", &desktop, true),
        [r#"hyprctl dispatch 'hl.dsp.focus({ window = "address:0xa" })'"#]
    );
    assert_eq!(
        lines("vai pro obsidian", &desktop, true),
        [r#"hyprctl dispatch 'hl.dsp.exec_cmd([[uwsm-app -- '\''obsidian.desktop'\'']])'"#]
    );
    // Roles always open a new window, like Super+Return.
    assert_eq!(
        lines("abre o terminal", &desktop, true),
        ["hyprctl dispatch 'hl.dsp.exec_cmd([[omarchy-launch-terminal]])'"]
    );
    // Direct launching, for a nested test compositor.
    assert_eq!(
        lines("abre o obsidian", &desktop, false),
        ["hyprctl dispatch 'hl.dsp.exec_cmd([[obsidian]])'"]
    );
    // A running window without a desktop entry can be focused but not launched.
    let thunderbird = Desktop {
        clients: vec![client("org.mozilla.Thunderbird", "0xd", 0)],
        active: None,
    };
    let mut voz = voz();
    let Routed::Run(plan) = voz.route("vai pro thunderbird", &thunderbird) else {
        panic!()
    };
    assert!(voz.commands(&plan, &thunderbird).unwrap()[0].argv[2].contains("address:0xd"));
    assert_eq!(
        voz.commands(&plan, &Desktop::default()),
        Err("org.mozilla.Thunderbird".into())
    );
}

#[test]
fn context_dependent_steps() {
    let terminal = Desktop {
        active: Some(Client {
            tags: vec!["terminal*".into()],
            ..client("com.mitchellh.ghostty", "0x1", 0)
        }),
        clients: vec![],
    };
    assert_eq!(
        lines("copia", &terminal, true),
        ["wtype -M ctrl -M shift -k c -m shift -m ctrl"]
    );
    assert_eq!(
        lines("cola", &terminal, true),
        ["wtype -M ctrl -M shift -k v -m shift -m ctrl"]
    );
    assert_eq!(
        lines("rola um pouco pra cima", &terminal, true),
        [
            r#"hyprctl dispatch 'hl.dsp.cursor.move({ x = 500, y = 350 })'"#,
            "wlrctl pointer scroll -60 0"
        ]
    );
    let browser = Desktop {
        active: Some(client("brave-browser", "0x2", 0)),
        clients: vec![],
    };
    assert_eq!(
        lines("copia", &browser, true),
        ["wtype -M ctrl -k c -m ctrl"]
    );
    let cmds = Executor { uwsm: true }
        .commands(&plan_of("vai para github.com"), &browser)
        .unwrap();
    let shown: Vec<String> = cmds.iter().map(Cmd::display).collect();
    assert_eq!(
        shown,
        [
            "wtype -M ctrl -k l -m ctrl",
            "wtype -- https://github.com",
            "wtype -k Return"
        ]
    );
    assert_eq!(
        cmds.iter().map(|c| c.settle_ms).collect::<Vec<_>>(),
        [0, 60, 20]
    );
    // Without a browser in front, the default browser opens the site.
    assert_eq!(
        lines(
            "vai pra g1 ponto globo ponto com",
            &Desktop::default(),
            true
        ),
        [
            r#"hyprctl dispatch 'hl.dsp.exec_cmd([[omarchy-launch-browser '\''https://g1.globo.com'\'']])'"#
        ]
    );
    // Consecutive key steps leave the app a moment.
    let cmds = Executor { uwsm: true }
        .commands(&plan_of("copia tudo"), &Desktop::default())
        .unwrap();
    assert_eq!(
        cmds.iter().map(|c| c.settle_ms).collect::<Vec<_>>(),
        [0, 40]
    );
    // A web app window is not a browser.
    assert!(!client("chrome-youtube.com__-Default", "0x3", 0).is_browser());
    assert!(client("brave-browser", "0x3", 0).is_browser());
}

#[test]
fn risky_plans_wait_for_a_spoken_yes() {
    let d = Desktop::default();
    let mut voz = voz();
    match voz.route("fecha a janela", &d) {
        Routed::Confirm { prompt, plan } => {
            assert_eq!(prompt, "Fechar a janela. Confirma?");
            assert_eq!(plan.risk, Risk::Confirm);
        }
        other => panic!("{other:?}"),
    }
    assert!(voz.recognizes("sim"));
    assert!(matches!(voz.route("sim", &d), Routed::Confirmed(_)));
    // Nothing pending any more.
    assert!(!voz.recognizes("sim"));
    assert_eq!(voz.route("sim", &d), Routed::Answer(AgentCmd::Yes));

    assert!(matches!(
        voz.route("aperta enter", &d),
        Routed::Confirm { .. }
    ));
    assert!(matches!(voz.route("não", &d), Routed::Denied(_)));
    assert_eq!(voz.route("não", &d), Routed::Answer(AgentCmd::No));

    // Any other utterance cancels the pending plan.
    assert!(matches!(
        voz.route("apaga tudo", &d),
        Routed::Confirm { .. }
    ));
    assert!(matches!(voz.route("rola pra baixo", &d), Routed::Run(_)));
    assert_eq!(voz.route("sim", &d), Routed::Answer(AgentCmd::Yes));

    assert!(matches!(
        voz.route("fecha a janela", &d),
        Routed::Confirm { .. }
    ));
    assert_eq!(voz.route("qual o tempo amanhã", &d), Routed::NoMatch);
    assert_eq!(voz.route("confirma", &d), Routed::Answer(AgentCmd::Yes));

    // "para" always stops and drops the pending plan.
    assert!(matches!(
        voz.route("fecha a janela", &d),
        Routed::Confirm { .. }
    ));
    assert_eq!(voz.route("para", &d), Routed::Stop);
    assert_eq!(voz.route("sim", &d), Routed::Answer(AgentCmd::Yes));

    // Safe plans run directly.
    for text in [
        "fecha a aba",
        "apaga a palavra",
        "trava a tela",
        "esc",
        "nova aba",
    ] {
        assert!(matches!(voz.route(text, &d), Routed::Run(_)), "{text}");
    }
}

#[test]
fn confirmation_expires() {
    let apps = sample();
    let ctx = ctx_with(&apps, &[], false);
    let mut router = Router::default();
    let t0 = Instant::now();
    assert!(matches!(
        router.route("fecha a janela", &ctx, t0),
        Routed::Confirm { .. }
    ));
    let late = t0 + router::CONFIRM_WINDOW + Duration::from_millis(1);
    assert_eq!(
        router.route("sim", &ctx, late),
        Routed::Answer(AgentCmd::Yes)
    );
}

#[test]
fn follow_ups_repeat_recent_commands_only() {
    let apps = sample();
    let ctx = ctx_with(&apps, &[], false);
    let mut router = Router::default();
    let t0 = Instant::now();
    assert_eq!(router.route("mais um pouco", &ctx, t0), Routed::NoMatch);
    assert!(matches!(
        router.route("rola pra cima", &ctx, t0),
        Routed::Run(_)
    ));
    match router.route("mais um pouco", &ctx, t0 + Duration::from_secs(2)) {
        Routed::Run(plan) => assert_eq!(plan.steps, [Step::Scroll(4)]),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        router.route("próxima aba", &ctx, t0),
        Routed::Run(_)
    ));
    match router.route("de novo", &ctx, t0 + Duration::from_secs(1)) {
        Routed::Run(plan) => assert_eq!(plan.command, C::Browser(B::NextTab)),
        other => panic!("{other:?}"),
    }
    let late = t0 + router::FOLLOW_UP_WINDOW + Duration::from_secs(5);
    assert_eq!(router.route("de novo", &ctx, late), Routed::NoMatch);
    assert_eq!(router.route("mais um pouco", &ctx, late), Routed::NoMatch);
}

#[test]
fn launch_lines_are_quoted() {
    use plan::{launch_line, lua_string};
    let spec = LaunchSpec {
        desktop_id: Some("Google Maps".into()),
        command: "x".into(),
        omarchy: None,
    };
    assert_eq!(
        launch_line(&spec, true),
        "uwsm-app -- 'Google Maps.desktop'"
    );
    assert_eq!(lua_string("a]]b"), "[=[a]]b]=]");
    assert_eq!(lua_string("plain"), "[[plain]]");
}

/// The grammar must answer in well under a millisecond, also for phrases
/// that fall through to the model.
#[test]
fn parser_is_fast() {
    let apps = AppCatalog::load();
    let ctx = Context {
        apps: Some(&apps),
        ..Context::default()
    };
    let phrases = [
        "abre o Brave",
        "vai pro Zed",
        "área três",
        "manda pra área dois",
        "fecha a janela",
        "tela cheia",
        "rola um pouco pra baixo",
        "vai pra g1 ponto globo ponto com",
        "aperta control shift t",
        "volume trinta e cinco",
        "responde o email do joão dizendo que eu chego às três",
        "abre o photoshop",
    ];
    // Warm up, then measure.
    for text in phrases {
        parse(text, &ctx);
    }
    let rounds = 200;
    let mut worst = Duration::ZERO;
    let start = Instant::now();
    for _ in 0..rounds {
        for text in phrases {
            let t = Instant::now();
            std::hint::black_box(parse(std::hint::black_box(text), &ctx));
            worst = worst.max(t.elapsed());
        }
    }
    let mean = start.elapsed() / (rounds * phrases.len() as u32);
    eprintln!(
        "voz-pt parse: {} apps, mean {:?}, worst {:?}",
        apps.entries.len(),
        mean,
        worst
    );
    assert!(mean < Duration::from_millis(1), "mean {mean:?}");
}
