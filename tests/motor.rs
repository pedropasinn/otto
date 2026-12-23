//! O binário de verdade, sem login, sessão, tela, tmux ou executáveis no PATH.
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

struct Bancada(PathBuf);

impl Bancada {
    fn nova() -> Self {
        let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("target/teste-motor-{}", std::process::id()));
        fs::create_dir_all(raiz.join("operador")).unwrap();
        Self(raiz)
    }

    fn chamar(&self, args: &[&str], entrada: Value) -> Value {
        let mut p = Command::new(env!("CARGO_BIN_EXE_op"))
            .args(args)
            .env_clear()
            .env("PATH", self.0.join("sem-comandos"))
            .env("HOME", &self.0)
            .env("XDG_CONFIG_HOME", &self.0)
            .env("XDG_CACHE_HOME", &self.0)
            .env("XDG_DATA_HOME", &self.0)
            .env("OP_SEM_TMUX", "1")
            .env("OP_SEM_AVISO", "1")
            .env("OP_MONITOR", "falso")
            .env("OP_JANELA_OPERADOR", "0xfalso")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = writeln!(p.stdin.take().unwrap(), "{entrada}");
        let r = p.wait_with_output().unwrap();
        serde_json::from_slice(&r.stdout).unwrap()
    }

    fn gancho(&self, frase: &str) -> Value {
        self.chamar(&["gancho"], json!({"prompt":frase}))
    }
}

impl Drop for Bancada {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn troca_sem_reiniciar_e_sem_liberar_o_prompt_por_engano() {
    let b = Bancada::nova();
    let op = |args: &[&str]| b.chamar(args, Value::Null);
    assert_eq!(op(&["motor"])["motor"], "claude");
    assert!(b.gancho("Quanto é oito mais quatro?")["hookSpecificOutput"]["additionalContext"].is_string());
    assert_eq!(op(&["motor", "codex"])["motor"], "codex");
    assert_eq!(op(&["motor", "invalido"])["ok"], false);
    assert_eq!(op(&["config"])["motor"], "codex");
    assert_eq!(b.gancho("Quanto é nove mais quatro?")["decision"], "block"); // nem setsid está disponível
    assert_eq!(b.gancho("")["decision"], "block");
    assert_eq!(b.gancho("/help")["decision"], "block");
    op(&["pausar"]);
    assert!(b.gancho("Quanto é sete mais quatro?")["reason"].as_str().unwrap().contains("Freio"));
    op(&["retomar"]);
    let previa = b.0.join("operador/previa.json");
    let agora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    fs::write(
        &previa,
        json!({"quando_ms":agora,"para":"Ana","campo":"Mensagem","janela":"0xfalso","tecla":"enter","texto":"Teste"}).to_string(),
    )
    .unwrap();
    // Pelo celular a confirmação por texto continua valendo (decisão de 22/12); na mesa,
    // um "sim" sem fala depois da prévia não envia.
    for frase in ["Sim."] {
        assert!(b.gancho(frase)["reason"].as_str().unwrap().contains("por voz"));
        assert!(previa.exists());
    }
    assert_eq!(b.gancho("Não.")["decision"], "block");
    assert!(!previa.exists());
    assert_eq!(op(&["motor", "claude"])["motor"], "claude");
    assert_eq!(op(&["config"])["modelo"], "claude-opus-5-6");
    assert!(b.gancho("Quanto é três mais quatro?")["hookSpecificOutput"].is_object());
}
