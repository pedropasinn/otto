// Os limites acompanham os 240 caracteres por campo emitidos por hud.rs.
function limpar(valor) {
  if (typeof valor !== "string") return ""
  var texto = valor.slice(0, 480)
    .replace(/[\s\u0000-\u001f\u007f-\u009f]+/g, " ")
    .replace(/[\u202a-\u202e\u2066-\u2069]/g, "").trim()
  var caracteres = Array.from(texto)
  return caracteres.length > 240 ? caracteres.slice(0, 239).join("") + "…" : texto
}

// Uma parte da resposta: mantém as quebras de linha, tira controles e limita o tamanho.
function limparParte(valor) {
  if (typeof valor !== "string") return ""
  var texto = valor.slice(0, 1200).replace(/[\u0000-\u0009\u000b-\u001f\u007f-\u009f]+/g, " ")
    .replace(/[\u202a-\u202e\u2066-\u2069]/g, "").replace(/[ ]+/g, " ").replace(/\n{2,}/g, "\n").trim()
  var caracteres = Array.from(texto)
  return caracteres.length > 400 ? caracteres.slice(0, 399).join("") + "…" : texto
}

function lerPartes(lista) {
  if (!Array.isArray(lista)) return []
  return lista.slice(0, 12).map(limparParte).filter(function(p) { return p !== "" })
}

function duracaoDaParte(parte) {
  return Math.min(15000, Math.max(7000, Array.from(parte).length * 65))
}

function evento(estado, frase, texto, quando, partes, pergunta, escuta) {
  var duracao
  switch (estado) {
  case "pausado": duracao = 0; break
  case "ouvindo":
  case "pensando":
  case "agindo": duracao = 180000; break
  case "entendendo": duracao = 8000; break
  case "sessao": duracao = 5000; break
  case "feito": duracao = 2500; break
  case "falhou": duracao = 6000; break
  case "pergunta": duracao = 40000; break
  case "pronto": duracao = Math.min(12000, Math.max(6000, limpar(texto).length * 65)); break
  default: return null
  }
  var lista = lerPartes(partes)
  if (lista.length && estado === "pronto") duracao = duracaoDaParte(lista[0])
  return { estado: estado, frase: limpar(frase), texto: limpar(texto), partes: lista, pergunta: limpar(pergunta),
           escuta: ["sessao", "ouvindo", "entendendo"].includes(escuta) ? escuta : "",
           quando: quando, fim: duracao ? quando + duracao : 0 }
}

function ler(bruto, agora) {
  if (!bruto || bruto.length > 32768) return null
  try {
    var dados = JSON.parse(bruto)
    var quando = dados.quando_ms
    if (!Number.isSafeInteger(quando) || quando < 0 || quando > agora) return null
    var atual = evento(dados.estado, dados.frase, dados.texto, quando, dados.partes, dados.pergunta, dados.escuta)
    return atual && (!atual.fim || agora < atual.fim) ? atual : null
  } catch (erro) {
    return null
  }
}

var modelos = ["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5", "claude-fable-5-2", "claude-opus-5-5", "claude-sonnet-5-5"]
var modelosCodex = ["gpt-6.3-astra", "gpt-6.2-sol", "gpt-6.1-terra", "gpt-6-luna"]
var esforcos = ["low", "medium", "high", "xhigh", "max"]

function valido(chave, valor) {
  switch (chave) {
  case "motor": return valor === "claude" || valor === "codex"
  case "modelo_codex": return modelosCodex.includes(valor)
  case "esforco_codex": return esforcos.includes(valor)
  case "modelo": return modelos.includes(valor)
  case "esforco": return esforcos.includes(valor)
  case "enviar_ms": return Number.isInteger(valor) && valor >= 200 && valor <= 3000
  default: return false
  }
}

function lerConfig(bruto) {
  var config = { enviar_ms: 0, modelo: "", esforco: "", motor: "", modelo_codex: "", esforco_codex: "" }
  if (typeof bruto !== "string" || bruto.length > 8192) return config
  try {
    var dados = JSON.parse(bruto)
    for (var chave of Object.keys(config))
      if (valido(chave, dados[chave])) config[chave] = dados[chave]
  } catch (erro) {}
  return config
}

// Tempo curto para a barra: "42 s", "3 min".
function tempoCurto(segundos) {
  var s = Math.max(0, Math.round(segundos))
  return s < 90 ? s + " s" : Math.round(s / 60) + " min"
}

// Os últimos pedidos com a resposta (ultimos.json), limitados e limpos.
function lerUltimos(bruto) {
  if (typeof bruto !== "string" || bruto.length > 16384) return []
  try {
    var dados = JSON.parse(bruto)
    if (!Array.isArray(dados)) return []
    return dados.slice(0, 5).map(function(d) {
      return { quando_ms: Number(d && d.quando_ms) || 0, pedido: limpar(d && d.pedido), resposta: limparParte(d && d.resposta) }
    }).filter(function(d) { return d.quando_ms > 0 && d.resposta !== "" })
  } catch (erro) { return [] }
}

// O que a mesa faz agora, a partir de `op mesa estado`. null quando não há pedido rodando.
function lerMesa(bruto) {
  if (typeof bruto !== "string" || bruto.length > 65536) return null
  try {
    var d = JSON.parse(bruto)
    if (!d || !d.rodando) return null
    var a = d.rodando.andamento || {}
    var n = function(v) { return Number.isSafeInteger(v) && v >= 0 ? v : 0 }
    var parada = n(a.comandos) === 0 ? n(a.rodando_ha_s) > 45 : n(a.ultimo_ha_s) > 90
    return { janela: d.janela === true, comandos: n(a.comandos), falhas: n(a.falhas), ultimo: n(a.ultimo_ha_s),
             ha: n(a.rodando_ha_s), parada: parada || d.janela !== true }
  } catch (erro) { return null }
}
