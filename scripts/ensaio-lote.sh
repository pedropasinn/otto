#!/usr/bin/env bash
# ensaio-lote.sh ARQUIVO.jsonl: roda cada ensaio {id, frase, preparo?, verifica?, limite?} na mesa,
# um por vez, e grava em ~/.cache/operador/ensaio/lote-resultados.jsonl. Ao fim cria ARQUIVO.fim.
set -u
arq=$1; dir=~/.cache/operador/ensaio; cd "$dir" || exit 1
rm -f "$arq.fim"
# Um lote por vez: espera a mesa ficar livre (outro lote ou pedido de verdade).
exec 9>"$dir/lote.trava"; flock 9
# O navegador da mesa junta uma aba por ensaio (chegou a 191 processos e 5 GB): fecha a janela
# dele entre um ensaio e outro; o próximo que precisar abre de novo.
fecha_navegador() {
  ass=$(jq -r .assinatura ~/.cache/operador/mesa-otto/ambiente.json)
  for a in $(HYPRLAND_INSTANCE_SIGNATURE=$ass hyprctl clients -j | jq -r '.[]|select(.class|test("brave"))|.address'); do
    HYPRLAND_INSTANCE_SIGNATURE=$ass hyprctl dispatch "hl.dsp.window.close({ window = \"address:$a\" })" >/dev/null; sleep 0.3
  done
  for i in 1 2 3 4 5 6; do pgrep -f 'operador/mesa/navegador' >/dev/null || return 0; sleep 0.5; done
  pkill -f 'operador/mesa/navegador' || true
}
faxina() {
  # Faxina: fecha na mesa as janelas de escritório, terminal e arquivos que os ensaios abriram.
  ass=$(jq -r .assinatura ~/.cache/operador/mesa-otto/ambiente.json)
  for a in $(HYPRLAND_INSTANCE_SIGNATURE=$ass hyprctl clients -j | jq -r '.[]|select(.class|test("libreoffice|foot|folio"))|.address'); do
    HYPRLAND_INSTANCE_SIGNATURE=$ass hyprctl dispatch "hl.dsp.window.close({ window = \"address:$a\" })" >/dev/null; sleep 0.3
  done
}
n=0
while IFS= read -r linha; do
  n=$((n+1)); [ $n -gt 1 ] && fecha_navegador; [ $((n % 8)) -eq 0 ] && faxina
  id=$(jq -r '.id // empty' <<<"$linha"); frase=$(jq -r '.frase // empty' <<<"$linha")
  [ -z "$id" ] || [ -z "$frase" ] && continue
  prep=$(jq -r '.preparo // ""' <<<"$linha"); ver=$(jq -r '.verifica // ""' <<<"$linha"); lim=$(jq -r '.limite // 300' <<<"$linha")
  [ -n "$prep" ] && (cd "$dir" && timeout 30 bash -c "$prep" >/dev/null 2>&1)
  r=$("$(dirname "$(readlink -f "$0")")/ensaio.sh" "$id" "$frase" "$lim" </dev/null)
  v=sem
  [ -n "$ver" ] && { if (cd "$dir" && timeout 30 bash -c "$ver" >/dev/null 2>&1); then v=passou; else v=falhou; fi; }
  completo=$(grep -F "\"nome\":\"$id\"" "$dir/resultados.jsonl" | tail -1)
  jq -c --arg v "$v" --arg c "$(jq -r '.criterio // ""' <<<"$linha")" '. + {verifica:$v, criterio:$c}' <<<"$completo" >> "$dir/lote-resultados.jsonl"
done < "$arq"
faxina
date +%H:%M:%S > "$arq.fim"
