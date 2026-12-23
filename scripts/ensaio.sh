#!/usr/bin/env bash
# ensaio.sh NOME "FRASE": manda um pedido de teste à mesa (modo ensaio), espera e mede.
# Saída: uma linha JSON em ~/.cache/operador/ensaio/resultados.jsonl
set -u
nome=$1; frase=$2; limite=${3:-420}
dir=~/.cache/operador/ensaio; mkdir -p "$dir"
command -v espera-memoria >/dev/null && espera-memoria 300 97
foco0=$(hyprctl activewindow -j | jq -r '.address // ""'); cur0=$(hyprctl cursorpos); roubou=nao
t0=$(date +%s%3N)
op mesa pedido --ensaio "$frase" >/dev/null
sleep 2
and='{}'
while :; do
  e=$(op mesa estado)
  [ "$(jq -r '.rodando==null' <<<"$e")" = true ] && break
  and=$(jq -c '.rodando.andamento' <<<"$e")
  # A mesa só "rouba" se a janela dela virar a ativa sem estar antes.
  [ "$(hyprctl activewindow -j | jq -r '.class // ""')" = aquamarine ] && [ "$(hyprctl clients -j | jq -r --arg a "$foco0" '.[]|select(.address==$a)|.class')" != aquamarine ] && roubou=sim
  [ $(( ($(date +%s%3N)-t0)/1000 )) -gt "$limite" ] && { op mesa parar >/dev/null; break; }
  sleep 2
done
t1=$(date +%s%3N)
resp=$(jq -r '.resposta' ~/.cache/operador/mesa-otto/ensaio-ultimo.json)
jq -nc --arg n "$nome" --arg f "$frase" --arg r "$resp" --argjson a "$and" --argjson s $(( (t1-t0)/1000 )) \
  --arg foco "$([ "$foco0" = "$(hyprctl activewindow -j | jq -r '.address // ""')" ] && echo igual || echo mudou)" \
  --arg cur "$([ "$cur0" = "$(hyprctl cursorpos)" ] && echo igual || echo mudou)" \
  --arg roubou "$roubou" '{nome:$n, s:$s, mesa_tomou_foco:$roubou, comandos:$a.comandos, falhas:$a.falhas, foco:$foco, ponteiro:$cur, frase:$f, resposta:$r}' | tee -a "$dir/resultados.jsonl" | jq -c '{nome,s,comandos,falhas,foco,ponteiro,r:(.resposta|.[:400])}'
