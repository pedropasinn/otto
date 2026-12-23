#!/usr/bin/env bash
# Instala o Otto nesta máquina (Omarchy/Hyprland). Pode ser rodado de novo: não duplica nada.
#   ./instalar.sh             compila, instala o `op`, a sessão, o plugin da barra e os atalhos
#   ./instalar.sh --celular   também liga o servidor do celular no login (precisa do Tailscale)
#   ./instalar.sh --sem-compilar   usa o binário já compilado em target/release
set -euo pipefail
AQUI=$(dirname "$(readlink -f "$0")")
CONFIG=${XDG_CONFIG_HOME:-$HOME/.config}
DADOS=${XDG_DATA_HOME:-$HOME/.local/share}
celular=nao; compilar=sim
for a in "$@"; do
  case $a in
    --celular) celular=sim ;;
    --sem-compilar) compilar=nao ;;
    *) echo "opção desconhecida: $a" >&2; exit 2 ;;
  esac
done

falta=()
for p in cargo hyprctl claude tmux foot wtype wlrctl wl-copy magick notify-send pw-record jq; do
  command -v "$p" >/dev/null || falta+=("$p")
done
if [ ${#falta[@]} -gt 0 ]; then
  echo "Faltam programas: ${falta[*]}" >&2
  echo "No Omarchy: omarchy pkg add rust tmux foot wtype wlrctl wl-clipboard imagemagick libnotify pipewire jq" >&2
  echo "O Claude Code se instala por https://claude.com/claude-code" >&2
  exit 1
fi
for p in tuios tailscale codex; do
  command -v "$p" >/dev/null || echo "Opcional, não instalado: $p"
done

if [ $compilar = sim ]; then
  (cd "$AQUI" && cargo build --release)
fi
[ -x "$AQUI/target/release/op" ] || { echo "não achei $AQUI/target/release/op" >&2; exit 1; }

mkdir -p "$HOME/.local/bin" "$DADOS/operador" "$CONFIG/operador"
ln -sfn "$AQUI/target/release/op" "$HOME/.local/bin/op"
echo "op instalado em ~/.local/bin/op"

# A sessão do Otto (manual, permissões e ganchos do Claude Code).
if [ -n "${OP_SESSAO:-}" ]; then
  echo "OP_SESSAO definido: a sessão fica em $OP_SESSAO"
elif [ ! -e "$DADOS/operador/sessao" ]; then
  ln -sfn "$AQUI/sessao" "$DADOS/operador/sessao"
  echo "sessão ligada em $DADOS/operador/sessao"
fi

# Plugin da barra do Omarchy.
if [ -d "$CONFIG/omarchy" ]; then
  mkdir -p "$CONFIG/omarchy/plugins"
  rm -rf "$CONFIG/omarchy/plugins/pedro.operador.novo"
  cp -r "$AQUI/plugin/pedro.operador" "$CONFIG/omarchy/plugins/pedro.operador.novo"
  if [ -d "$CONFIG/omarchy/plugins/pedro.operador" ]; then
    guarda="${XDG_CACHE_HOME:-$HOME/.cache}/operador/plugin-anterior.$(date +%s)"
    mkdir -p "$(dirname "$guarda")" && mv "$CONFIG/omarchy/plugins/pedro.operador" "$guarda"
  fi
  mv "$CONFIG/omarchy/plugins/pedro.operador.novo" "$CONFIG/omarchy/plugins/pedro.operador"
  if ! grep -q '"pedro.operador"' "$CONFIG/omarchy/shell.json" 2>/dev/null && command -v omarchy >/dev/null; then
    omarchy bar put pedro.operador --section center || echo "ponha o plugin na barra: omarchy bar put pedro.operador --section center"
  fi
  echo "plugin da barra instalado"
else
  echo "Sem ~/.config/omarchy: o plugin da barra não foi instalado (o Otto funciona sem ele)."
fi

# Atalhos do teclado numérico.
ATALHOS="$CONFIG/hypr/bindings.lua"
if [ -f "$ATALHOS" ]; then
  if grep -q 'op escuta iniciar\|escuta iniciar' "$ATALHOS"; then
    echo "atalhos já presentes em $ATALHOS"
  else
    cp "$ATALHOS" "$ATALHOS.bak.$(date +%s)"
    { echo; cat "$AQUI/config/atalhos.lua"; } >> "$ATALHOS"
    echo "atalhos acrescentados a $ATALHOS (cópia de segurança ao lado)"
  fi
else
  echo "Não achei $ATALHOS: copie os atalhos de config/atalhos.lua para a sua configuração do Hyprland."
fi

# Servidor do celular, no login.
if [ $celular = sim ]; then
  INICIO="$CONFIG/hypr/autostart.lua"
  if [ -f "$INICIO" ] && ! grep -q 'op serve' "$INICIO"; then
    cp "$INICIO" "$INICIO.bak.$(date +%s)"
    echo 'o.launch_on_start(os.getenv("HOME") .. "/.local/bin/op serve --vigiar")' >> "$INICIO"
    echo "servidor do celular ligado no login; o endereço sai com: op serve endereco"
  fi
fi

if command -v hyprctl >/dev/null && [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]; then
  hyprctl reload >/dev/null 2>&1 || true
  erros=$(hyprctl configerrors 2>/dev/null || true)
  [ -z "$erros" ] || echo "O Hyprland apontou erros na configuração: $erros"
fi

cat <<FIM

Pronto. Falta só você:
  1. Entre na sua conta do Claude Code uma vez (rode: claude). O ditado já vem ligado na sessão do Otto.
  2. Segure o 8 uma vez: o Otto abre o terminal dele, escondido. Aperte 0 para vê-lo e aceite a pasta na primeira vez.
  3. Segure o 8 de novo, diga "abre o navegador" e solte.
FIM
