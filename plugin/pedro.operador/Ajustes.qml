import QtQuick
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui
import "Estado.js" as Estado

Column {
  id: painel
  required property var strings
  required property string estado
  required property string quadro
  required property bool aberto
  property bool conversa: false
  property bool mudo: false
  // Entregas dos trabalhos em segundo plano no último dia (no máximo três).
  property string recentes: "[]"
  // Últimos pedidos com a resposta, e o que a mesa faz agora.
  property string ultimos: "[]"
  property var mesa: null
  readonly property var pedidos: {
    var agoraMs = agora
    return Estado.lerUltimos(ultimos).filter(function(a) { return agoraMs - a.quando_ms < 86400000 }).slice(0, 3)
  }
  readonly property string linhaMesa: {
    if (!mesa) return ""
    if (!mesa.janela) return strings.t("mesa.semJanela")
    if (mesa.parada) return strings.t("mesa.parada").arg(Estado.tempoCurto(mesa.comandos ? mesa.ultimo : mesa.ha))
    if (!mesa.comandos) return strings.t("mesa.comecando").arg(Estado.tempoCurto(mesa.ha))
    return strings.t("mesa.andando").arg(mesa.comandos).arg(Estado.tempoCurto(mesa.ultimo))
  }
  property double agora: Date.now()
  readonly property var entregas: {
    var agoraMs = agora
    try { return JSON.parse(recentes).filter(function(a) { return agoraMs - a.quando_ms < 86400000 }) } catch (erro) { return [] }
  }
  function haQuanto(ms) {
    if (agora - ms < 60000) return strings.t("ha.agora")
    var min = Math.max(1, Math.round((agora - ms) / 60000))
    return min < 60 ? strings.t("ha.min").arg(min) : strings.t("ha.h").arg(Math.round(min / 60))
  }
  signal retomado()
  signal fechar()

  readonly property string op: Quickshell.env("HOME") + "/.local/bin/op"
  readonly property bool pausado: estado === "pausado"
  readonly property color tinta: Commons.Color.popups.text
  readonly property color tom: pausado ? Commons.Color.warning : estado === "falhou"
    ? Commons.Color.urgent : estado === "livre" ? Util.alpha(tinta, 0.7) : Commons.Color.accent
  property var salvos: Estado.lerConfig("")
  property var escolhas: salvos
  // op config informa o que foi salvo, sem identificar a sessão em execução.
  // Guarde os valores anteriores até desfazer a mudança ou reiniciar com êxito.
  property var sessao: null
  readonly property bool noCodex: salvos.motor === "codex"
  readonly property bool pendente: !!sessao && !!salvos.modelo && !!salvos.esforco
    && (salvos.modelo !== sessao.modelo || salvos.esforco !== sessao.esforco)
  readonly property bool ocupado: ler.running || gravar.running || enviar.running || acao.running
  property string erro: ""
  spacing: Style.spacing.xxxl
  Keys.onEscapePressed: fechar()

  onAbertoChanged: {
    agora = Date.now()
    if (!aberto || ocupado) return
    erro = ""
    ler.running = true
  }

  Process {
    id: ler
    command: [painel.op, "config"]
    stdout: StdioCollector { id: saida }
    onExited: function(codigo) {
      var config = Estado.lerConfig(codigo === 0 ? saida.text : "")
      painel.salvos = config
      painel.escolhas = config
      if (!config.enviar_ms || !config.modelo || !config.esforco) painel.erro = "erro.ler"
      if (!painel.pendente && config.modelo && config.esforco) painel.sessao = null
    }
  }

  function alterar(chave, valor) {
    if (ler.running || acao.running || !Estado.valido(chave, valor)
        || escolhas[chave] === valor) return
    erro = ""
    escolhas = Object.assign({}, escolhas, { [chave]: valor })
    enviar.restart()
  }

  // Agrupa cliques seguidos e serializa as gravações das três chaves.
  Timer {
    id: enviar
    interval: 250
    onTriggered: {
      if (gravar.running) return
      for (var chave of ["modelo", "esforco", "modelo_codex", "esforco_codex", "enviar_ms"]) {
        var valor = painel.escolhas[chave]
        if (valor === painel.salvos[chave] || !Estado.valido(chave, valor)) continue
        gravar.chave = chave
        gravar.valor = valor
        gravar.command = [painel.op, "config", chave, String(valor)]
        gravar.running = true
        return
      }
    }
  }
  Process {
    id: gravar
    property string chave
    property var valor
    onExited: function(codigo) {
      if (codigo === 0) {
        if (chave !== "enviar_ms" && !painel.sessao) painel.sessao = painel.salvos
        painel.salvos = Object.assign({}, painel.salvos, { [chave]: valor })
        if (!painel.pendente) painel.sessao = null
      } else if (painel.escolhas[chave] === valor) {
        painel.escolhas = Object.assign({}, painel.escolhas, { [chave]: painel.salvos[chave] })
        painel.erro = "erro.salvar"
      }
      if (Object.keys(painel.salvos).some(k => painel.escolhas[k] !== painel.salvos[k]))
        enviar.restart()
    }
  }

  Process {
    id: acao
    function executar(argumentos) {
      if (running) return
      painel.erro = ""
      command = [painel.op].concat(argumentos)
      running = true
    }
    onExited: function(codigo) {
      if (codigo !== 0) painel.erro = command[2] === "reiniciar" ? "erro.reiniciar" : "erro.acao"
      else {
        if (command[2] === "reiniciar") painel.sessao = null
        if (command[1] === "retomar") painel.retomado()
        painel.fechar()
      }
    }
  }

  component Linha: Rectangle {
    width: painel.width
    height: Style.spacing.hairline
    color: Util.alpha(painel.tinta, 0.14)
  }

  component Seletor: Column {
    id: seletor
    required property string chave
    required property var valores
    // Os seletores do Codex usam os mesmos rótulos ("Modelo", "Esforço").
    readonly property string base: chave.replace("_codex", "")
    spacing: Style.spacing.md
    enabled: !ler.running && !acao.running && !!painel.salvos.modelo && !!painel.salvos.esforco

    Rotulo {
      text: painel.strings.t(seletor.base)
      color: Util.alpha(painel.tinta, 0.7)
    }
    Dropdown {
      id: lista
      width: parent.width
      showLabel: false
      options: seletor.valores.map(v => ({ value: v, label: painel.strings.t(seletor.base + "." + v) }))
      value: painel.escolhas[seletor.chave]
      onChanged: function(v) {
        // O Dropdown atribui o valor antes do sinal. Restaure a ligação para
        // refletir também falhas de gravação e leituras na próxima abertura.
        value = Qt.binding(() => painel.escolhas[seletor.chave])
        if (enabled) painel.alterar(seletor.chave, v)
      }
      Connections {
        target: painel
        function onAbertoChanged() { if (!painel.aberto) lista.close() }
      }
    }
  }

  component Passo: Rotulo {
    required property bool aumentar
    readonly property var controle: aumentar ? campo.field.up : campo.field.down
    width: Style.space(30)
    height: campo.field.height
    x: aumentar !== campo.field.mirrored ? campo.field.width - width : 0
    horizontalAlignment: Text.AlignHCenter
    verticalAlignment: Text.AlignVCenter
    text: aumentar ? "+" : "−"
    font.pixelSize: Style.font.title
    color: controle.pressed || controle.hovered ? Commons.Color.accent : painel.tinta
    opacity: enabled ? 1 : 0.35
  }

  Row {
    width: parent.width
    spacing: Style.spacing.lg
    Otto {
      id: marca
      quadro: painel.quadro
      cor: painel.pausado ? Commons.Color.warning : Commons.Color.accent
      altura: Style.space(20)
      anchors.verticalCenter: parent.verticalCenter
    }
    Rotulo {
      text: painel.strings.t("nome")
      font.bold: true
      font.pixelSize: Style.font.title
      width: parent.width - estadoAtual.width - marca.width - parent.spacing * 2
      anchors.verticalCenter: parent.verticalCenter
    }
    Rotulo {
      id: estadoAtual
      text: painel.strings.t("estado." + painel.estado)
      color: painel.tom
      anchors.verticalCenter: parent.verticalCenter
    }
  }

  Rotulo {
    visible: painel.linhaMesa !== ""
    width: parent.width
    text: painel.linhaMesa
    color: painel.mesa && painel.mesa.parada ? Commons.Color.warning : Util.alpha(painel.tinta, 0.85)
  }

  Linha { visible: painel.pedidos.length > 0 }

  Column {
    width: parent.width
    spacing: Style.spacing.lg
    visible: painel.pedidos.length > 0
    Rotulo {
      text: painel.strings.t("ultimos")
      color: Util.alpha(painel.tinta, 0.7)
    }
    Repeater {
      model: painel.pedidos
      Column {
        required property var modelData
        width: painel.width
        spacing: Style.spacing.xs
        Row {
          width: parent.width
          spacing: Style.spacing.lg
          Rotulo {
            text: modelData.pedido || "…"
            font.bold: true
            width: parent.width - quandoPedido.width - parent.spacing
          }
          Rotulo {
            id: quandoPedido
            text: painel.haQuanto(modelData.quando_ms)
            color: Util.alpha(painel.tinta, 0.7)
          }
        }
        Rotulo {
          width: parent.width
          text: modelData.resposta
          wrapMode: Text.Wrap
          maximumLineCount: 2
          color: Util.alpha(painel.tinta, 0.85)
        }
      }
    }
  }

  Linha { visible: painel.entregas.length > 0 }

  Column {
    width: parent.width
    spacing: Style.spacing.lg
    visible: painel.entregas.length > 0
    Rotulo {
      text: painel.strings.t("entregues")
      color: Util.alpha(painel.tinta, 0.7)
    }
    Repeater {
      model: painel.entregas
      Column {
        required property var modelData
        width: painel.width
        spacing: Style.spacing.xs
        Row {
          width: parent.width
          spacing: Style.spacing.lg
          Rotulo {
            text: modelData.nome
            font.bold: true
            color: modelData.nivel >= 4 ? Commons.Color.urgent : modelData.nivel === 3 ? Commons.Color.warning : painel.tinta
            width: parent.width - quando.width - parent.spacing
          }
          Rotulo {
            id: quando
            text: painel.haQuanto(modelData.quando_ms)
            color: Util.alpha(painel.tinta, 0.7)
          }
        }
        Rotulo {
          width: parent.width
          text: modelData.texto
          wrapMode: Text.Wrap
          maximumLineCount: 3
          color: Util.alpha(painel.tinta, 0.85)
        }
      }
    }
  }

  Linha {}

  Row {
    width: parent.width
    spacing: Style.spacing.lg
    Repeater {
      model: ["claude", "codex"]
      Button {
        required property string modelData
        readonly property bool atual: painel.salvos.motor === modelData
        width: Math.floor((painel.width - parent.spacing) / 2)
        enabled: !!painel.salvos.motor && !painel.ocupado && !atual
        text: (atual ? "✓  " : "") + (modelData === "claude" ? "Claude" : "Codex")
        foreground: atual ? Commons.Color.accent : painel.tinta
        background: Util.alpha(foreground, atual ? 0.16 : 0.07)
        onClicked: acao.executar(["motor", modelData])
      }
    }
  }

  Row {
    visible: painel.noCodex
    width: parent.width
    spacing: Style.spacing.lg
    Seletor {
      id: modeloCodex
      width: Math.floor((parent.width - parent.spacing) / 2)
      chave: "modelo_codex"
      valores: Estado.modelosCodex.includes(painel.salvos.modelo_codex) || !painel.salvos.modelo_codex
        ? Estado.modelosCodex : Estado.modelosCodex.concat([painel.salvos.modelo_codex])
    }
    Seletor {
      width: parent.width - modeloCodex.width - parent.spacing
      chave: "esforco_codex"
      valores: Estado.esforcos
    }
  }

  Row {
    visible: !painel.noCodex
    width: parent.width
    spacing: Style.spacing.lg
    Seletor {
      id: modelo
      width: Math.floor((parent.width - parent.spacing) / 2)
      chave: "modelo"
      valores: Estado.modelos
    }
    Seletor {
      width: parent.width - modelo.width - parent.spacing
      chave: "esforco"
      valores: Estado.esforcos
    }
  }

  Column {
    visible: painel.pendente && !painel.noCodex
    width: parent.width
    spacing: Style.spacing.lg
    Rotulo {
      width: parent.width
      text: painel.strings.t("aviso.reiniciar")
      color: Util.alpha(painel.tinta, 0.75)
    }
    Button {
      width: parent.width
      enabled: !painel.ocupado
      opacity: enabled ? 1 : 0.5
      text: painel.strings.t("reiniciar")
      foreground: Commons.Color.accent
      background: Util.alpha(Commons.Color.accent, 0.12)
      onClicked: if (painel.pendente && !painel.ocupado) acao.executar(["terminal", "reiniciar"])
    }
  }

  Linha {}

  Column {
    width: parent.width
    spacing: Style.spacing.lg
    Rotulo {
      text: painel.strings.t("teclado")
      color: Util.alpha(painel.tinta, 0.7)
    }
    Repeater {
      model: ["8", "5", "9", "6", "0"]
      Row {
        required property string modelData
        width: painel.width
        spacing: Style.spacing.xl
        Rectangle {
          id: tecla
          width: Style.space(25)
          height: Style.space(21)
          radius: Math.min(Style.cornerRadius, Style.spacing.sm)
          color: Util.alpha(painel.tinta, 0.07)
          border.color: Util.alpha(painel.tinta, 0.18)
          border.width: Style.spacing.hairline
          Rotulo {
            anchors.centerIn: parent
            text: modelData
            font.bold: true
          }
        }
        Rotulo {
          anchors.verticalCenter: parent.verticalCenter
          width: parent.width - tecla.width - parent.spacing
          text: painel.strings.t("tecla." + modelData)
        }
      }
    }
  }

  Linha {}

  Row {
    width: parent.width
    spacing: Style.spacing.lg
    Rotulo {
      width: parent.width - campo.width - parent.spacing
      anchors.verticalCenter: parent.verticalCenter
      text: painel.strings.t("atraso")
    }
    NumberField {
      id: campo
      width: fieldWidth
      fieldWidth: Style.space(116)
      foreground: painel.tinta
      enabled: painel.salvos.enviar_ms > 0 && !ler.running && !acao.running
      opacity: painel.salvos.enviar_ms ? 1 : 0
      from: 200
      to: 3000
      stepSize: 50
      value: painel.escolhas.enviar_ms || from
      field.leftPadding: Style.space(30)
      field.rightPadding: Style.space(30)
      field.up.indicator: Passo { aumentar: true }
      field.down.indicator: Passo { aumentar: false }
      field.locale: Qt.locale(Commons.I18n.formatLocale)
      field.textFromValue: function(n) { return Commons.I18n.formatNumber(n) }
      onModified: function(n) {
        if (!enabled) return
        painel.alterar("enviar_ms", Math.max(from, Math.min(to, Math.round(n / stepSize) * stepSize)))
        // A edição pode substituir o vínculo interno do SpinBox. Reponha-o
        // para refletir o passo, uma falha de gravação ou uma nova leitura.
        field.value = Qt.binding(function() { return campo.value })
      }
    }
  }

  Rotulo {
    width: parent.width
    visible: painel.erro !== ""
    color: Commons.Color.urgent
    text: painel.erro ? painel.strings.t(painel.erro) : ""
  }

  // Conversa contínua (o mesmo que a tecla 5): liga e desliga o microfone aberto.
  Button {
    width: parent.width
    text: painel.strings.t(painel.conversa ? "pararOuvir" : "conversar")
    iconText: painel.conversa ? "󰓛" : "󰍬"
    foreground: painel.conversa ? "#0b1220" : painel.tinta
    background: painel.conversa ? "#6ea8ff" : Util.alpha(painel.tinta, 0.07)
    onClicked: {
      Quickshell.execDetached([painel.op, "sessao", "alternar"])
      painel.fechar()
    }
  }

  Row {
    width: parent.width
    spacing: Style.spacing.lg
    enabled: !acao.running
    Button {
      id: pausa
      width: Math.round((parent.width - parent.spacing) * 0.39)
      enabled: painel.conversa
      opacity: enabled ? 1 : 0.45
      text: painel.strings.t(painel.mudo ? "abrirMic" : "mudo")
      iconText: painel.mudo ? "󰍬" : "󰍭"
      foreground: Commons.Color.accent
      background: Util.alpha(Commons.Color.accent, 0.12)
      onClicked: acao.executar(["mudo"])
    }
    Button {
      width: parent.width - pausa.width - parent.spacing
      iconText: "󰞷"
      text: painel.strings.t("terminal")
      foreground: painel.tinta
      background: Util.alpha(painel.tinta, 0.07)
      onClicked: acao.executar(["terminal", "alternar"])
    }
  }

  // Freio: enquanto ligado, o Otto não executa nenhuma ação no computador.
  Button {
    width: parent.width
    enabled: !acao.running
    text: painel.strings.t(painel.pausado ? "soltarFreio" : "freio")
    iconText: painel.pausado ? "󰐊" : "󰜺"
    foreground: painel.pausado ? Commons.Color.warning : painel.tinta
    background: Util.alpha(painel.pausado ? Commons.Color.warning : painel.tinta, painel.pausado ? 0.16 : 0.07)
    onClicked: acao.executar(painel.pausado ? ["retomar"] : ["pausar", "freio do painel"])
  }
}
