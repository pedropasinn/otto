import QtQuick
import Quickshell
import qs.Commons

Item {
  id: otto
  required property string quadro
  required property color cor
  property real altura: Style.bar.iconSize

  // A janela conhece a escala fracionária mesmo quando a tela informa 2.
  readonly property real escala: QsWindow.window?.devicePixelRatio || Screen.devicePixelRatio
  readonly property real passo: Math.max(1, Math.round(altura * escala / 17)) / escala
  implicitWidth: 21 * passo
  implicitHeight: 17 * passo

  // Um deslocamento da barra também muda a origem física da grade.
  TransformWatcher {
    id: posicao
    a: otto.Window.window?.contentItem ?? null
    b: otto
  }
  readonly property point origem: {
    posicao.transform
    return mapToItem(null, (width - implicitWidth) / 2, (height - implicitHeight) / 2)
  }

  // Cópia de marca/otto.txt para que o plugin seja autônomo.
  readonly property var grade: [
    ".......#######.......",
    ".....###########.....",
    ".....###########.....",
    "....#############....",
    "....#############....",
    "....###..###..###....",
    "....###..###..###....",
    "....###..###..###....",
    "....###..###..###....",
    ".##.#############.##.",
    "###.#############.###",
    "#####################",
    ".###################.",
    "....###..###..###....",
    "....###..###..###....",
    "...###...###...###...",
    "...##....###....##..."
  ]

  // Cada trecho contínuo ocupa um retângulo. Prepare os três quadros uma
  // única vez e reaproveite os mesmos itens nas trocas de expressão.
  function trechos(alteracoes) {
    var lista = []
    for (var y = 0; y < grade.length; ++y) {
      var linha = alteracoes[y] || grade[y]
      var acesos = /#+/g
      var trecho
      while ((trecho = acesos.exec(linha)) !== null)
        lista.push({ x: trecho.index, y: y, largura: trecho[0].length })
    }
    return lista
  }
  readonly property var normal: trechos({})
  readonly property var bracos: trechos({
    8:  ".##.###..###..###.##.",
    9:  "###.#############.###",
    10: "#####################",
    11: ".###################.",
    12: "..#################..",
    15: "....###..###..###....",
    16: "...###...###...###..."
  })
  readonly property var fechados: trechos({
    5: "....#############....",
    6: "....#############....",
    7: "....##...###...##....",
    8: "....#############...."
  })

  readonly property var desenho: quadro === "fechado" ? fechados : quadro === "erguido" ? bracos : normal
  Item {
    // O renderizador por software arredonda dimensões locais fracionárias.
    // Mantenha os trechos inteiros e aplique o passo à grade de uma só vez.
    transformOrigin: Item.TopLeft
    scale: otto.passo
    x: (otto.width - otto.implicitWidth) / 2 + Math.round(otto.origem.x * otto.escala) / otto.escala - otto.origem.x
    y: (otto.height - otto.implicitHeight) / 2 + Math.round(otto.origem.y * otto.escala) / otto.escala - otto.origem.y
    Repeater {
      model: Math.max(otto.normal.length, otto.bracos.length, otto.fechados.length)
      Rectangle {
        required property int index
        readonly property var trecho: otto.desenho[index]
        x: trecho ? trecho.x : 0
        y: trecho ? trecho.y : 0
        width: trecho ? trecho.largura : 0
        height: 1
        antialiasing: false
        smooth: false
        color: otto.cor
      }
    }
  }
}
