#!/usr/bin/env python3
"""Mede cada etapa dos pedidos feitos ao Otto e gera uma página com barras empilhadas.

Fontes: ~/.cache/operador/tempos.jsonl (marcações do próprio `op`, a partir de 22/12/2026)
incluindo as rodadas do Codex, e as transcrições da sessão do Otto no Claude Code.

    python3 scripts/medir.py            gera ~/.cache/operador/medida/painel.html
    python3 scripts/medir.py --abrir    gera e abre no navegador
    python3 scripts/medir.py --tudo     inclui os dias anteriores (o padrão é só hoje)
"""
import base64, datetime as dt, difflib, glob, json, os, re, statistics, sys, unicodedata

AQUI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, AQUI)
import roteiro

CACHE = os.path.join(os.environ.get("XDG_CACHE_HOME", os.path.expanduser("~/.cache")), "operador", "")
def _pasta_sessao():
    """A mesma regra do `op`: OP_SESSAO, a pasta instalada, ou a do repositório."""
    dados = os.environ.get("XDG_DATA_HOME", os.path.expanduser("~/.local/share"))
    for p in (os.environ.get("OP_SESSAO"), os.path.join(dados, "operador", "sessao"), os.path.join(os.path.dirname(AQUI), "sessao")):
        if p and os.path.isdir(p):
            return os.path.realpath(p)
    return os.path.join(os.path.dirname(AQUI), "sessao")

# O Claude Code guarda as conversas numa pasta com o caminho da sessão, trocando "/" por "-".
SESSOES = os.path.expanduser("~/.claude/projects/" + re.sub(r"[^A-Za-z0-9]", "-", _pasta_sessao()) + "/")
SAIDA = CACHE + "medida/painel.html"

ETAPAS = [
    ("espera", "Fim da fala até enviar", "#257de0"),
    ("entrega", "Transcrição e entrega", "#f47230"),
    ("gancho", "Triagem do pedido", "#00b894"),
    ("primeiro", "Modelo: primeiro passo", "#f2a600"),
    ("comandos", "Comandos na tela", "#ee7fac"),
    ("entre", "Modelo entre comandos", "#008a17"),
    ("final", "Modelo: resposta final", "#6a4ce2"),
    ("exibir", "Exibição da resposta", "#ec4647"),
]


def ms_de(iso):
    return int(dt.datetime.fromisoformat(iso.replace("Z", "+00:00")).timestamp() * 1000)


def norm(s):
    s = unicodedata.normalize("NFD", s.lower())
    s = "".join(c for c in s if unicodedata.category(c) != "Mn")
    return re.sub(r"[^a-z0-9 ]", "", s).strip()


def turnos():
    """Cada pedido que chegou ao modelo: instante, eventos e duração de cada passo."""
    saida = []
    for f in sorted(glob.glob(SESSOES + "*.jsonl"), key=os.path.getmtime):
        atual = None
        for linha in open(f, encoding="utf-8", errors="replace"):
            try:
                d = json.loads(linha)
            except ValueError:
                continue
            t = d.get("type")
            if t not in ("user", "assistant", "system") or d.get("isSidechain") or not d.get("timestamp"):
                continue
            quando = ms_de(d["timestamp"])
            c = (d.get("message") or {}).get("content")
            if t == "user" and isinstance(c, str):
                atual = {"frase": c.strip(), "t0": quando, "ev": []}
                saida.append(atual)
            elif atual is None:
                continue
            elif t == "user" and isinstance(c, list) and c and c[0].get("type") == "tool_result":
                atual["ev"].append(("res", quando, ""))
            elif t == "assistant":
                for x in c or []:
                    if x.get("type") == "tool_use":
                        e = x.get("input") or {}
                        atual["ev"].append(("uso", quando, (e.get("command") or e.get("file_path") or x.get("name") or "")[:110]))
                    elif x.get("type") == "text" and x.get("text", "").strip():
                        atual["ev"].append(("txt", quando, x["text"].strip()[:160]))
    return [t for t in saida if t["ev"] and not t["frase"].startswith("<")]


def etapas_do_turno(t, inicio):
    """Divide o turno em passos do modelo e comandos, a partir de `inicio` (ms)."""
    e = {"primeiro": 0, "comandos": 0, "entre": 0, "final": 0}
    cmds, ref, pend, primeiro, houve_cmd = [], inicio, None, True, False
    for tipo, quando, texto in t["ev"]:
        if tipo == "uso":
            if ref is not None:
                e["primeiro" if primeiro else "entre"] += max(0, quando - ref)
                primeiro, ref = False, None
            pend = (quando, texto)
        elif tipo == "res" and pend:
            e["comandos"] += quando - pend[0]
            cmds.append({"cmd": pend[1], "ms": quando - pend[0]})
            pend, ref, houve_cmd = None, quando, True
        elif tipo == "txt" and ref is not None:
            e["primeiro" if primeiro else ("final" if houve_cmd else "entre")] += max(0, quando - ref)
            primeiro, ref = False, None
    resposta = next((x[2] for x in reversed(t["ev"]) if x[0] == "txt"), "")
    return e, cmds, resposta, t["ev"][-1][1]


def id_do_roteiro(frase, via):
    alvo, achados = norm(frase), []
    for i, f in roteiro.itens():
        if difflib.SequenceMatcher(None, alvo, norm(f)).ratio() >= 0.8:
            achados.append(i)
    if not achados:
        return ""
    prefere = {"conversa": "G", "celular": "H"}.get(via)
    return next((i for i in achados if prefere and i.startswith(prefere)), next((i for i in achados if i[0] not in "GH"), achados[0]))


def rodadas_codex(p, eventos, inicio):
    """Reconstrói as rodadas pelo id do pedido. Uma captura em paralelo não é uma rodada."""
    passos = []
    for x in eventos:
        tipo = x["ev"]
        if tipo == "codex":
            p.update(modelo=x["modelo"], esforco=x["esforco"])
        elif tipo == "codex_uso":
            passos.append(("uso", x["ms"], x["cmd"]))
        elif tipo == "codex_res":
            passos.append(("res", x["ms"], ""))
        elif tipo == "codex_txt":
            passos.append(("txt", x["ms"], ""))
    fim = next((x for x in eventos if x["ev"] == "resposta" and x["estado"] != "agindo"), None)
    if not fim or fim["estado"] != "pronto" or fim.get("via") == "erro" or not passos:
        p["completo"] = False
        p["resposta"] = (fim or {}).get("texto", "Sem resposta")
        return
    e, p["cmds"], _, ultimo = etapas_do_turno({"ev": passos}, inicio)
    p["e"].update(e)
    p["e"]["exibir"] = max(0, fim["ms"] - ultimo)
    p["resposta"] = fim.get("texto", "")
    p["fim"] = fim.get("via") == "fim"


def medidos(todos_turnos):
    """Pedidos com todas as etapas, a partir das marcações do `op`."""
    try:
        ev = []
        with open(CACHE + "tempos.jsonl", encoding="utf-8") as arquivo:
            for linha in arquivo:
                try:
                    ev.append(json.loads(linha))
                except ValueError:
                    continue
    except FileNotFoundError:
        return []
    ev.sort(key=lambda x: x["ms"])
    por_pedido = {}
    for x in ev:
        if x.get("pedido"):
            por_pedido.setdefault(x["pedido"], []).append(x)
    pedidos, anterior = [], 0
    for g in [x for x in ev if x["ev"] == "gancho"]:
        if g.get("destino") == "ignorado" or not g.get("frase"):
            anterior = g["ms"]
            continue
        antes = [] if g.get("celular") else [x for x in ev if anterior < x["ms"] <= g["ms"]]
        solta = next((x for x in reversed(antes) if x["ev"] in ("tecla_soltou", "fala_fim") and g["ms"] - x["ms"] < 12000), None)
        enter = next((x for x in antes if x["ev"] == "enter" and solta and x["ms"] >= solta["ms"]), None)
        via = "gancho" if g.get("celular") is False else "texto"
        if solta:
            via = "conversa" if solta["ev"] == "fala_fim" else "tecla"
            if any(x["ev"] == "celular_voz" and g["ms"] - x["ms"] < 60000 for x in antes):
                via = "celular"
        começo = next((x for x in reversed(antes) if x["ev"] in ("tecla_baixou", "fala_inicio") and solta and x["ms"] <= solta["ms"]), None)
        p = {"frase": g["frase"], "quando": g["ms"], "via": via, "destino": g.get("destino", ""), "e": {k: 0 for k, _, _ in ETAPAS},
             "fala": (solta["ms"] - começo["ms"]) if começo and solta else None, "cmds": [], "resposta": "", "completo": True}
        if solta and enter:
            p["e"]["espera"] = enter["ms"] - solta["ms"]
            p["e"]["entrega"] = max(0, g["ms"] - enter["ms"])
        elif solta:
            p["e"]["entrega"] = g["ms"] - solta["ms"]
        p["e"]["gancho"] = g.get("dur", 0)
        fim_gancho = g["ms"] + g.get("dur", 0)
        p["motor"] = g.get("motor", "claude")
        eventos = por_pedido.get(g.get("pedido"), [])
        if g.get("destino") == "modelo" and p["motor"] == "codex":
            rodadas_codex(p, eventos, fim_gancho)
        elif g.get("destino") == "modelo":
            t = min((t for t in todos_turnos if -3000 < t["t0"] - g["ms"] < 6000), key=lambda t: abs(t["t0"] - g["ms"]), default=None)
            if t:
                t["usado"] = True
                e, p["cmds"], p["resposta"], ultimo = etapas_do_turno(t, fim_gancho)
                p["e"].update(e)
                r = next((x for x in ev if x["ev"] == "resposta" and x.get("motor") != "codex" and x.get("estado") == "pronto" and 0 <= x["ms"] - ultimo < 5000), None)
                p["e"]["exibir"] = (r["ms"] - ultimo) if r else 0
        p["ops"] = [{"cmd": x.get("cmd", ""), "ms": x.get("dur", 0)} for x in ev if x["ev"] == "op" and
                    (x.get("pedido") == g.get("pedido") if x.get("pedido") else
                     p["motor"] != "codex" and fim_gancho <= x["ms"] <= fim_gancho + sum(p["e"].values()) + 500)]
        p["total"] = sum(p["e"].values())
        p["id"] = id_do_roteiro(p["frase"], via)
        pedidos.append(p)
        anterior = g["ms"]
    return pedidos


def historicos(todos_turnos):
    """Pedidos antigos: só o que a transcrição guarda (do envio ao modelo em diante)."""
    saida = []
    for t in todos_turnos:
        if t.get("usado"):
            continue
        e, cmds, resposta, _ = etapas_do_turno(t, t["t0"])
        p = {"frase": t["frase"][:120], "quando": t["t0"], "via": "", "destino": "modelo", "e": {k: 0 for k, _, _ in ETAPAS},
             "fala": None, "cmds": cmds, "resposta": resposta, "completo": False, "ops": [], "id": ""}
        p["e"].update(e)
        p["total"] = sum(p["e"].values())
        if p["total"] < 600000:
            saida.append(p)
    return saida


def resumo(pedidos):
    grupos = [("Direto, sem modelo", lambda p: p["destino"] == "direto"), ("Modelo, sem comando", lambda p: p["destino"] == "modelo" and not p["cmds"]),
              ("Modelo, 1 comando", lambda p: len(p["cmds"]) == 1), ("Modelo, 2 ou 3 comandos", lambda p: 2 <= len(p["cmds"]) <= 3),
              ("Modelo, 4 ou mais comandos", lambda p: len(p["cmds"]) >= 4)]
    saida = []
    por_motor = sorted({p.get("motor", "claude") for p in pedidos})
    for motor, nome, filtro in ((m, n, f) for m in por_motor for n, f in grupos):
        xs = [p for p in pedidos if p.get("motor", "claude") == motor and filtro(p)
              and (motor != "codex" or p["completo"])]
        if len(por_motor) > 1 or motor == "codex":
            nome = motor.capitalize() + " · " + nome
        if xs:
            saida.append({"nome": nome, "n": len(xs), "e": {k: round(statistics.median(p["e"][k] for p in xs)) for k, _, _ in ETAPAS},
                          "total": round(statistics.median(p["total"] for p in xs))})
    return saida


def main():
    # Por padrão só o dia de hoje; `--tudo` inclui os dias anteriores.
    corte = 0 if "--tudo" in sys.argv else int(dt.datetime.combine(dt.date.today(), dt.time()).timestamp() * 1000)
    tt = [t for t in turnos() if t["t0"] >= corte]
    med = [p for p in medidos(tt) if p["quando"] >= corte]
    hist = historicos(tt)
    tudo = sorted(hist + med, key=lambda p: p["quando"])
    soma = {k: sum(p["e"][k] for p in tudo) for k, _, _ in ETAPAS}
    dados = {"etapas": [{"k": k, "nome": n, "cor": c} for k, n, c in ETAPAS], "medidos": med, "historico": tudo,
             "resumo_medidos": resumo(med), "resumo_tudo": resumo(tudo), "soma": soma, "gerado": int(dt.datetime.now().timestamp() * 1000)}
    fonte = base64.b64encode(open(os.path.join(AQUI, "..", "src", "figtree.woff2"), "rb").read()).decode()
    pagina = open(os.path.join(AQUI, "painel.html"), encoding="utf-8").read()
    pagina = pagina.replace("/*FONTE*/", fonte).replace("/*DADOS*/", json.dumps(dados, ensure_ascii=False).replace("</", "<\\/"))
    os.makedirs(os.path.dirname(SAIDA), exist_ok=True)
    open(SAIDA, "w", encoding="utf-8").write(pagina)
    print(f"medidos por completo: {sum(p['completo'] for p in med)} | histórico: {len(tudo)} | {SAIDA}")
    if "--abrir" in sys.argv:
        os.system(f"setsid -f xdg-open '{SAIDA}' >/dev/null 2>&1")


if __name__ == "__main__":
    main()
