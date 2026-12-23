import QtQuick
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui
import "Estado.js" as Estado

BarWidget {
  id: root
  moduleName: "pedro.operador"
  implicitWidth: botao.implicitWidth
  implicitHeight: botao.implicitHeight

  // --set debugEstado=feito debugFrase="Área três" debugTexto="✓ feito em 30 ms"
  // --set popupOpen=true abre os ajustes. Sem debugEstado, vale o arquivo.
  property string debugEstado: ""
  property string debugFrase: ""
  property string debugTexto: ""
  property bool popupOpen: false
  property int debugDecorrido: 0
  property string debugUltimos: ""

  property var recebido: null
  readonly property var atual: debugEstado
    ? Estado.evento(debugEstado, debugFrase, debugTexto, 0, debugPartes ? debugPartes.split("|") : [], debugFrase) : recebido
  readonly property string estado: atual ? atual.estado : "livre"
  // Vale o arquivo de pausa, não só o último aviso: o ícone mostra a pausa enquanto ela durar.
  readonly property bool pausado: estado === "pausado" || pausaArquivo.existia
  readonly property string pasta: Quickshell.env("HOME") + "/.cache/operador/"
  readonly property bool bloqueado: !!bar && bar.sessionLocked === true
  onBloqueadoChanged: if (bloqueado) close()

  function close() { popupOpen = false }

  // Resposta em partes: a tecla 6 avança, a 4 volta. A última resposta fica guardada por
  // alguns minutos, e as teclas a trazem de volta depois de o aviso sumir.
  property int pagina: 0
  property var guardado: null
  property int debugPagina: 0
  property string debugPartes: ""
  function passar(delta) {
    if (!recebido && guardado && Date.now() - guardado.quando < 300000) {
      recebido = guardado
      delta = 0
    }
    if (!recebido || !recebido.partes || recebido.partes.length < 1) return
    pagina = Math.max(0, Math.min(recebido.partes.length - 1, pagina + delta))
    expirar.interval = Estado.duracaoDaParte(recebido.partes[pagina])
    expirar.restart()
  }
  FileView {
    path: root.pasta + "hud-pagina.json"
    watchChanges: true
    printErrors: false
    property double visto: Date.now()
    onFileChanged: reload()
    onLoaded: {
      try {
        var d = JSON.parse(text())
        if (Number.isSafeInteger(d.quando_ms) && d.quando_ms > visto && (d.delta === 1 || d.delta === -1)) {
          visto = d.quando_ms
          root.passar(d.delta)
        }
      } catch (erro) {}
    }
  }

  function receber(bruto) {
    expirar.stop()
    recebido = Estado.ler(bruto, Date.now())
    pausaArquivo.reload()
    pagina = 0
    if (recebido && recebido.partes && recebido.partes.length > 1) guardado = recebido
    if (recebido && recebido.fim) {
      expirar.interval = Math.max(1, recebido.fim - Date.now())
      expirar.start()
    }
  }

  Timer {
    id: expirar
    onTriggered: root.recebido = null
  }

  FileView {
    path: root.pasta + "hud.json"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.receber(text())
    onLoadFailed: root.receber("")
  }

  // Tentáculos: quantos trabalham em segundo plano e quantos avisos esperam.
  property int debugRodando: -1
  property int debugAvisos: -1
  property var tentaculos: ({ rodando: 0, avisos: 0, decisoes: 0 })
  property string recentes: "[]"
  readonly property int rodando: debugRodando >= 0 ? debugRodando : tentaculos.rodando
  readonly property int avisos: debugAvisos >= 0 ? debugAvisos : tentaculos.avisos
  function lerTentaculos(bruto) {
    var zero = { rodando: 0, avisos: 0, decisoes: 0 }
    try {
      var d = JSON.parse(bruto)
      var n = function(v) { return Number.isSafeInteger(v) && v > 0 ? Math.min(v, 99) : 0 }
      tentaculos = { rodando: n(d.rodando), avisos: n(d.avisos), decisoes: n(d.decisoes) }
      var lista = []
      var bruta = Array.isArray(d.recentes) ? d.recentes.slice(0, 3) : []
      for (var i = 0; i < bruta.length; i++) {
        var a = bruta[i] || {}
        lista.push({ nome: String(a.nome || "").slice(0, 60), texto: String(a.texto || "").slice(0, 220), nivel: n(a.nivel), quando_ms: Number(a.quando_ms) || 0 })
      }
      recentes = JSON.stringify(lista)
    } catch (erro) { tentaculos = zero; recentes = "[]" }
  }
  FileView {
    path: root.pasta + "tentaculos.json"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.lerTentaculos(text())
    onLoadFailed: root.lerTentaculos("")
  }

  // O op retomar apaga a pausa e pode deixar o mesmo hud.json no disco.
  FileView {
    id: pausaArquivo
    path: root.pasta + "pausa"
    watchChanges: true
    printErrors: false
    property bool existia: false
    onFileChanged: reload()
    onLoaded: existia = true
    onLoadFailed: function(erro) {
      if (existia && erro === FileViewError.FileNotFound && root.recebido?.estado === "pausado")
        root.recebido = null
      existia = false
    }
  }

  // Últimos pedidos com a resposta, para o cartão.
  property string ultimos: "[]"
  FileView {
    path: root.pasta + "ultimos.json"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.ultimos = text()
    onLoadFailed: root.ultimos = "[]"
  }

  // A mesa: enquanto houver pedido rodando lá, pergunta ao op a cada 5 s o que ela já fez.
  // Parada, sem janela ou sem comandos aparece como aviso, para ninguém achar que anda.
  property string debugMesa: ""
  property bool mesaAtiva: false
  property var mesaLida: null
  // Teste: --set debugMesa=16-25-70-1 (comandos, último há s, rodando há s, tem janela).
  readonly property var mesa: {
    if (!debugMesa) return mesaLida
    var v = debugMesa.split("-").map(Number)
    return Estado.lerMesa(JSON.stringify({ janela: v[3] === 1, rodando: { andamento: { comandos: v[0], ultimo_ha_s: v[1], rodando_ha_s: v[2] } } }))
  }
  FileView {
    path: root.pasta + "mesa-otto/atual.json"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: { root.mesaAtiva = true; if (!consultaMesa.running) consultaMesa.running = true }
    onLoadFailed: { root.mesaAtiva = false; root.mesaLida = null }
  }
  Process {
    id: consultaMesa
    command: [Quickshell.env("HOME") + "/.local/bin/op", "mesa", "estado"]
    stdout: StdioCollector { id: saidaMesa }
    onExited: function(codigo) {
      root.mesaLida = codigo === 0 && root.mesaAtiva ? Estado.lerMesa(saidaMesa.text) : null
      if (!root.mesaLida) root.mesaAtiva = false
    }
  }
  Timer {
    running: root.mesaAtiva && !root.bloqueado
    repeat: true
    interval: 5000
    onTriggered: if (!consultaMesa.running) consultaMesa.running = true
  }

  // Há quanto tempo o pedido atual está sendo trabalhado (pensando ou agindo).
  property double inicioTrabalho: 0
  property double agora: Date.now()
  readonly property int decorrido: piscando && inicioTrabalho > 0 ? Math.max(0, Math.round((agora - inicioTrabalho) / 1000)) : 0
  Timer {
    running: root.piscando && root.visible && !root.bloqueado
    repeat: true
    interval: 1000
    onTriggered: root.agora = Date.now()
  }

  // Conversa contínua (tecla 5): o ícone fica aceso enquanto ela está ligada.
  property bool conversa: false
  property bool mudo: false
  readonly property color corConversa: "#6ea8ff"
  FileView {
    path: root.pasta + "conversa.json"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: {
      try {
        var d = JSON.parse(text())
        root.conversa = d.ligada === true && Number.isSafeInteger(d.quando_ms)
        root.mudo = root.conversa && d.mudo === true
      } catch (erro) { root.conversa = false; root.mudo = false }
    }
    onLoadFailed: { root.conversa = false; root.mudo = false }
  }

  Marcas { pasta: root.pasta; bloqueado: root.bloqueado }

  Commons.Translations { id: idiomas; directory: Qt.resolvedUrl("i18n") }

  // Um só relógio mantém o Otto da barra e o do cartão no mesmo quadro.
  readonly property bool ouvindo: estado === "ouvindo"
  readonly property bool piscando: estado === "pensando" || estado === "agindo"
  readonly property string quadro: pausado ? "fechado"
    : gesto.running && gesto.alternado ? (ouvindo ? "erguido" : "fechado") : "normal"
  onEstadoChanged: gesto.alternado = false
  onPiscandoChanged: { agora = Date.now(); inicioTrabalho = piscando ? agora : 0 }
  Timer {
    id: gesto
    property bool alternado: false
    running: root.visible && !root.bloqueado && (root.ouvindo || root.piscando) && Style.duration(1) > 0
    repeat: true
    interval: Style.duration(root.ouvindo ? 280 : alternado ? 125 : 3200)
    onTriggered: alternado = !alternado
    onRunningChanged: if (!running) alternado = false
  }

  WidgetButton {
    id: botao
    anchors.fill: parent
    bar: root.bar
    // BarIconButton redimensionaria a grade pelo lado maior.
    hasVisualContent: true
    labelVisible: false
    fixedWidth: vertical ? barSize : Style.bar.iconSlot
    fixedHeight: vertical ? Style.bar.iconSlot : barSize
    dimmed: root.estado === "livre" && !root.pausado && !root.popupOpen && !tooltipHovered && root.avisos === 0 && root.rodando === 0 && !root.conversa
    active: root.pausado || root.ouvindo || root.conversa
    // Segurando a tecla: cor de destaque do tema. Conversa contínua ligada: azul.
    activeColor: root.pausado ? Commons.Color.warning : root.mudo ? Util.alpha(root.corConversa, 0.45)
      : root.conversa ? root.corConversa : Commons.Color.accent
    tooltipText: root.atual || root.popupOpen ? ""
      : root.avisos > 0 ? idiomas.t("dica.avisos").arg(root.avisos)
      : root.rodando > 0 ? idiomas.t("dica.trabalhando").arg(root.rodando) : idiomas.t("nome")
    onPressed: function(b) {
      if (b !== Qt.LeftButton) return
      root.popupOpen = !root.popupOpen
      // Abrir o cartão conta como ter visto os avisos dos tentáculos.
      if (root.popupOpen && root.avisos > 0 && root.bar) root.bar.run("$HOME/.local/bin/op avisos >/dev/null 2>&1")
    }
    Otto {
      anchors.fill: parent
      scale: botao.pressScale
      altura: Style.bar.iconSize
      cor: botao.active ? botao.activeColor : botao.foreground
      quadro: root.quadro
    }
    // Número pequeno no canto: avisos à espera (cor de atenção) ou, sem avisos, quantos trabalham.
    Text {
      visible: root.avisos > 0 || root.rodando > 0
      textFormat: Text.PlainText
      text: String(root.avisos > 0 ? root.avisos : root.rodando)
      color: root.avisos > 0 ? Commons.Color.warning : botao.foreground
      opacity: root.avisos > 0 ? 1 : 0.7
      font.family: Style.font.family
      font.pixelSize: Math.round(Style.bar.iconSize * 0.5)
      font.bold: true
      anchors.right: parent.right
      anchors.bottom: parent.bottom
      anchors.rightMargin: Math.round(Style.bar.iconSize * 0.08)
      anchors.bottomMargin: Math.round(Style.bar.iconSize * 0.12)
    }
  }

  // O aviso usa só a geometria da barra. Não deve dispensar outro painel
  // nem se registrar como painel interativo ao chegar um evento de voz.
  QtObject {
    id: geometria
    readonly property string position: root.bar ? root.bar.position : "top"
    readonly property int barSize: root.barSize
    readonly property var activePopout: null
    function barSizeFor(nome) {
      return root.bar && typeof root.bar.barSizeFor === "function"
        ? root.bar.barSizeFor(nome) : barSize
    }
    function requestPopout(dono) {}
  }

  PopupCard {
    id: aviso
    objectName: "aviso"
    anchorItem: root
    bar: geometria
    triggerMode: "hover"
    centerOnBar: true
    mask: Region {}
    open: !!root.bar && !!root.atual && !root.bloqueado && !root.popupOpen
      && !ajustes.visible && !root.bar.activePopout
    padding: Style.spacing.xl
    borderSpec: Border.flat(Util.mix(Commons.Color.popups.background, Commons.Color.popups.text, 0.21), Style.spacing.hairline)
    contentWidth: fittedContentWidth(Math.ceil(mensagem.larguraNatural) + 2 * (padding + Style.spacing.sm)
      + Border.left(borderSpec) + Border.right(borderSpec), Style.space(408))
    contentHeight: fittedContentHeight(mensagem.implicitHeight)

    Aviso {
      id: mensagem
      // Preserva o tamanho e o conteúdo durante a saída do cartão.
      property var ultimo: ({ estado: "livre", frase: "", texto: "" })
      Connections {
        target: root
        function onAtualChanged() { if (root.atual) mensagem.ultimo = root.atual }
      }
      dados: root.atual || ultimo
      quadro: root.quadro
      strings: idiomas
      pagina: root.debugEstado ? root.debugPagina : root.pagina
      decorrido: root.debugDecorrido > 0 ? root.debugDecorrido : root.decorrido
      mesa: root.mesa
      anchors.horizontalCenter: parent.horizontalCenter
      width: Math.max(1, parent.width - Style.spacing.sm * 2)
    }
  }

  PopupCard {
    id: ajustes
    objectName: "ajustes"
    anchorItem: root
    owner: root
    bar: root.bar
    triggerMode: "click"
    open: !!root.bar && root.popupOpen && !root.bloqueado
    borderSpec: aviso.borderSpec
    padding: Style.spacing.huge
    contentWidth: fittedContentWidth(Style.space(340))
    contentHeight: fittedContentHeight(painel.implicitHeight)

    Ajustes {
      id: painel
      width: parent.width
      strings: idiomas
      estado: root.pausado ? "pausado" : root.estado
      conversa: root.conversa
      mudo: root.mudo
      quadro: root.quadro
      aberto: root.popupOpen
      recentes: root.recentes
      ultimos: root.debugUltimos || root.ultimos
      mesa: root.mesa
      onRetomado: if (root.recebido?.estado === "pausado") root.recebido = null
      onFechar: root.close()
    }
  }
}
