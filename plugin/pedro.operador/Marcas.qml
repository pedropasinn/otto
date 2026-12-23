import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import qs.Commons
import qs.Commons as Commons

// Camada transparente por cima de tudo, sem entrada: o Otto aponta o que está fazendo.
// O op grava as formas em marcas.json; aqui só se desenha. Somem sozinhas.
Scope {
  id: raiz
  required property string pasta
  property bool bloqueado: false
  property var marcas: []

  function ler(bruto) {
    sumir.stop()
    var lista = []
    try {
      if (bruto && bruto.length <= 8192) {
        var d = JSON.parse(bruto)
        var idade = Date.now() - d.quando_ms
        var maior = 0
        if (Number.isSafeInteger(d.quando_ms) && idade >= 0 && Array.isArray(d.marcas)) {
          for (var m of d.marcas.slice(0, 8)) {
            var ok = ["x", "y", "l", "a", "ms"].every(k => Number.isSafeInteger(m[k]) && m[k] >= 0 && m[k] <= 20000)
            if (!ok || typeof m.monitor !== "string" || !["anel", "caixa"].includes(m.tipo)) continue
            if (idade >= m.ms) continue
            lista.push({ tipo: m.tipo, monitor: m.monitor, x: m.x, y: m.y, l: m.l, a: m.a, resta: m.ms - idade })
            maior = Math.max(maior, m.ms - idade)
          }
        }
        if (lista.length) { sumir.interval = maior; sumir.start() }
      }
    } catch (erro) { lista = [] }
    marcas = lista
  }

  // Deixe ao menos um pixel livre entre faixas de linhas próximas.
  function folgaVertical(m, lista) {
    var folga = 2
    for (var outra of lista) {
      if (outra === m || outra.tipo !== "caixa") continue
      if (outra.x >= m.x + m.l || m.x >= outra.x + outra.l) continue
      var distancia = Math.max(outra.y - m.y - m.a, m.y - outra.y - outra.a)
      if (distancia >= 0) folga = Math.min(folga, Math.max(0, Math.floor((distancia - 1) / 2)))
    }
    return folga
  }

  Timer { id: sumir; onTriggered: raiz.marcas = [] }

  FileView {
    path: raiz.pasta + "marcas.json"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: raiz.ler(text())
    onLoadFailed: raiz.ler("")
  }

  Variants {
    model: Quickshell.screens

    PanelWindow {
      id: camada
      required property var modelData
      readonly property var minhas: raiz.marcas.filter(m => m.monitor === modelData.name)

      screen: modelData
      visible: minhas.length > 0 && !raiz.bloqueado
      color: "transparent"
      anchors { top: true; bottom: true; left: true; right: true }
      exclusionMode: ExclusionMode.Ignore
      mask: Region {}
      WlrLayershell.layer: WlrLayer.Overlay
      WlrLayershell.keyboardFocus: WlrKeyboardFocus.None
      WlrLayershell.namespace: "otto-marcas"

      Repeater {
        model: camada.minhas

        // "texto" e "caixa" chegam como caixas. Para um botão pequeno,
        // "ponto" indica o centro sem distinguir o controle pelo tamanho.
        Rectangle {
          id: marca
          required property var modelData
          readonly property bool anel: modelData.tipo === "anel"
          readonly property int folgaY: anel ? 0 : raiz.folgaVertical(modelData, camada.minhas)
          readonly property int entrada: Math.min(Style.duration(160), Math.floor(modelData.resta / 2))
          readonly property int saida: Math.min(Style.duration(110), Math.floor(modelData.resta / 3))
          property bool acesa: false

          width: anel ? 40 : modelData.l + 8
          height: anel ? width : modelData.a + 2 * folgaY
          x: modelData.x - (anel ? width / 2 : 4)
          y: modelData.y - (anel ? height / 2 : folgaY)
          radius: anel ? width / 2 : Math.min(5, height / 3)
          color: anel ? "transparent" : Util.alpha(Commons.Color.accent, 0.22)
          border.width: anel ? 2 : 0
          border.color: Commons.Color.accent
          antialiasing: true
          opacity: acesa ? 1 : 0

          Component.onCompleted: acesa = true
          Behavior on opacity {
            NumberAnimation {
              duration: marca.acesa ? marca.entrada : marca.saida
              easing.type: Easing.OutCubic
            }
          }

          // Um pulso de aproximação. As faixas nunca se movem sobre as letras.
          NumberAnimation on scale {
            running: marca.anel && marca.entrada > 0
            from: 1.15
            to: 1
            duration: Math.min(Style.duration(210), marca.entrada * 2)
            easing.type: Easing.OutCubic
          }

          // O prazo do op é tempo de leitura, inclusive com animações desativadas.
          Timer {
            interval: marca.modelData.resta - marca.saida
            running: true
            onTriggered: marca.acesa = false
          }
        }
      }
    }
  }
}
