import QtQuick
import qs.Commons
import qs.Commons as Commons
import "Estado.js" as Estado

Row {
  id: aviso
  required property var dados
  required property var strings
  required property string quadro
  property int pagina: 0
  // Segundos de trabalho no pedido atual e o que a mesa faz (null se nada roda lá).
  property int decorrido: 0
  property var mesa: null
  readonly property bool trabalhando: estado === "pensando" || estado === "agindo"
  readonly property string linhaMesa: {
    if (!mesa) return ""
    if (!mesa.janela) return strings.t("mesa.semJanela")
    if (mesa.parada) return strings.t("mesa.parada").arg(Estado.tempoCurto(mesa.comandos ? mesa.ultimo : mesa.ha))
    if (!mesa.comandos) return strings.t("mesa.comecando").arg(Estado.tempoCurto(mesa.ha))
    return strings.t("mesa.andando").arg(mesa.comandos).arg(Estado.tempoCurto(mesa.ultimo))
  }
  readonly property var partes: dados.partes || []
  readonly property bool emPartes: partes.length > 0 && (estado === "pronto" || estado === "pergunta")
  readonly property int atual: Math.max(0, Math.min(partes.length - 1, pagina))

  readonly property string estado: dados.estado
  readonly property bool resultado: estado === "feito" || estado === "falhou"
  readonly property color destaque: estado === "sessao" ? "#6ea8ff" : estado === "falhou" ? Commons.Color.urgent
    : estado === "pausado" || estado === "pergunta" ? Commons.Color.warning : Commons.Color.accent
  readonly property string titulo: {
    if (estado === "pausado") return dados.texto ? dados.texto.replace(/^⏸\s*/, "") : strings.t("aviso.pausado")
    if (emPartes) return partes[atual]
    if (resultado && dados.frase) return dados.frase
    if (["pergunta", "agindo", "pronto"].includes(estado) && dados.texto) return dados.texto
    return strings.t("estado." + estado)
  }
  readonly property string detalhe: {
    if (resultado) return dados.texto
    if (emPartes) return estado === "pergunta" ? dados.frase : dados.pergunta
    if (estado === "pergunta") return dados.frase || strings.t("aviso.confirmar")
    if (estado === "pensando") return dados.frase
    return ""
  }
  readonly property string icone: {
    switch (estado) {
    case "pausado": return "󰏤"
    case "pergunta": return escuta ? "" : "󰋗"
    case "agindo": return "󰞷"
    case "pronto": return "󰄬"
    case "entendendo": return "󰦖"
    default: return ""
    }
  }
  readonly property string escuta: estado === "pergunta" ? (dados.escuta || "") : ""
  readonly property bool mostrarOtto: estado === "ouvindo" || estado === "pensando" || estado === "sessao" || escuta !== ""
  readonly property int recuo: icone || mostrarOtto ? Style.space(20) + spacing : 0
  readonly property real larguraNatural: recuo + Math.max(principal.implicitWidth + (tempo.visible ? tempo.implicitWidth + Style.spacing.lg : 0),
    apoio.implicitWidth, daMesa.visible ? daMesa.implicitWidth : 0)
  spacing: Style.spacing.lg

  Item {
    visible: aviso.recuo > 0
    width: Style.space(20)
    height: Math.round(principal.height / Math.max(1, principal.lineCount))
    Rotulo {
      anchors.centerIn: parent
      text: aviso.icone
      font.pixelSize: Style.font.iconLarge
      color: aviso.destaque
    }

    Otto {
      visible: aviso.mostrarOtto
      anchors.fill: parent
      altura: Style.space(16)
      cor: aviso.destaque
      quadro: aviso.quadro
    }
  }

  Column {
    width: Math.max(1, aviso.width - aviso.recuo)
    spacing: Style.spacing.sm
    Item {
      width: parent.width
      height: principal.height
      Rotulo {
        id: principal
        width: parent.width - (tempo.visible ? tempo.implicitWidth + Style.spacing.lg : 0)
        text: aviso.titulo
        font.pixelSize: Style.font.subtitle
        maximumLineCount: aviso.emPartes ? 7 : aviso.estado === "pronto" ? 6 : aviso.estado === "agindo" ? 1 : 2
        wrapMode: maximumLineCount === 1 ? Text.NoWrap : Text.Wrap
        color: aviso.estado === "falhou" && !aviso.detalhe ? aviso.destaque : Commons.Color.popups.text
      }
      Rotulo {
        id: tempo
        // A partir de 5 s de trabalho, o tempo corre ao lado: mostra que ele não travou.
        visible: aviso.trabalhando && aviso.decorrido >= 5
        anchors.right: parent.right
        text: Estado.tempoCurto(aviso.decorrido)
        font.pixelSize: Style.font.subtitle
        color: Util.alpha(Commons.Color.popups.text, 0.55)
      }
    }
    Rotulo {
      id: apoio
      visible: text !== ""
      width: parent.width
      text: aviso.detalhe
      maximumLineCount: 2
      wrapMode: Text.Wrap
      color: aviso.resultado || aviso.emPartes ? aviso.destaque : Util.alpha(Commons.Color.popups.text, 0.75)
    }
    Rotulo {
      visible: aviso.estado === "pergunta" && aviso.dados.frase !== ""
      width: parent.width
      text: strings.t(aviso.escuta === "entendendo" ? "aviso.entendendo" : aviso.escuta ? "aviso.ouvindoResposta" : "aviso.confirmar")
      color: Util.alpha(Commons.Color.popups.text, 0.75)
    }
    Rotulo {
      id: daMesa
      visible: aviso.linhaMesa !== "" && !aviso.emPartes
      width: parent.width
      text: aviso.linhaMesa
      color: aviso.mesa && aviso.mesa.parada ? Commons.Color.warning : Util.alpha(Commons.Color.popups.text, 0.55)
    }
    Rotulo {
      visible: aviso.emPartes && aviso.partes.length > 1
      width: parent.width
      horizontalAlignment: Text.AlignRight
      text: (aviso.atual + 1) + " / " + aviso.partes.length
      color: Util.alpha(Commons.Color.popups.text, 0.55)
    }
  }
}
