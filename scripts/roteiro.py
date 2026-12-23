"""Roteiro de testes do Otto: a mesma lista gera o .md e identifica os pedidos na medição."""
BLOCOS = [
    ("A. Comandos diretos (segure o 8)", "Devem sair na hora, sem passar pelo modelo.", [
        ("A1", "Abre o Zed."),
        ("A2", "Volta pro Brave."),
        ("A3", "Rola para baixo."),
        ("A4", "Rola para cima."),
        ("A5", "Abre uma aba nova."),
        ("A6", "Fecha essa aba."),
        ("A7", "Vai para a área de trabalho dois."),
        ("A8", "Volta para a área de trabalho um."),
    ]),
    ("B. Perguntas sem ação (segure o 8)", "Só o modelo responde, sem mexer em nada.", [
        ("B1", "Que horas são agora?"),
        ("B2", "Qual janela está em foco?"),
        ("B3", "Quantas abas estão abertas no navegador?"),
    ]),
    ("C. Uma ação com o modelo (segure o 8)", "Deixe um vídeo do YouTube aberto em uma aba antes de começar.", [
        ("C1", "Vai para a aba do YouTube."),
        ("C2", "Dá play no vídeo."),
        ("C3", "Pausa o vídeo."),
        ("C4", "Entra no WhatsApp."),
        ("C5", "Abre o Gmail."),
    ]),
    ("D. Ler a tela (segure o 8)", "Fique em uma página com bastante texto, por exemplo um artigo.", [
        ("D1", "Qual é o título desta página?"),
        ("D2", "Resume esta página em uma frase."),
        ("D3", "Onde está o botão de pesquisar nesta página?"),
        ("D4", "Me explica em detalhes tudo o que tem nesta página."),
    ]),
    ("E. Vários passos (segure o 8)", "", [
        ("E1", "Abre uma aba nova e pesquisa a previsão do tempo para amanhã."),
        ("E2", "Procura no meu Drive o arquivo da avaliação psicológica."),
        ("E3", "Abre o YouTube e pesquisa aula de análise real."),
    ]),
    ("F. Mensagem com prévia (segure o 8)", "No WhatsApp, usando o grupo Notas. Depois da pergunta, responda sem apertar nada.", [
        ("F1", "Manda no grupo Notas: teste do Otto número um."),
        ("F2", "Pode enviar."),
        ("F3", "Manda no grupo Notas: teste do Otto número dois."),
        ("F4", "Não, cancela."),
    ]),
    ("I. A tarefa que falhou hoje (segure o 8)", "Deixe a conversa \"Alternativas ao ADB\" aberta em uma aba e o Claude Code aberto no Zed.", [
        ("I1", "Abre aquela conversa do ChatGPT sobre a Alexa."),
        ("I2", "Copia essa conversa inteira e cola no Claude Code que está aberto no Zed."),
    ]),
    ("G. Escuta contínua (aperte o 5 uma vez)", "Fale as frases em seguida, sem apertar nada entre elas.", [
        ("G1", "Volta pro Brave."),
        ("G2", "Qual janela está em foco?"),
        ("G3", "Vai para a aba do YouTube e dá play no vídeo."),
        ("G4", "Pausa o vídeo."),
        ("G5", "Fica no mudo."),
        ("G6", "Abre o Zed."),
    ]),
    ("H. Celular (app do Otto)", "", [
        ("H1", "Que horas são no computador?"),
        ("H2", "Qual janela está em foco agora?"),
        ("H3", "Volta pro Brave."),
    ]),
]
NOTAS = {
    "D3": "Ele deve circular o lugar na tela.",
    "D4": "A resposta deve vir em partes: tecla 6 avança, tecla 4 volta.",
    "F2": "Sem apertar tecla: o microfone abre sozinho depois da pergunta.",
    "F4": "Também sem apertar tecla.",
    "G4": "Com o vídeo tocando alto, espere 20 segundos calado antes desta frase: o Otto não pode reagir ao som do vídeo.",
    "G5": "Depois dela diga qualquer coisa: ele deve ignorar. Aperte o 9 para reabrir o microfone.",
    "G6": "Logo depois, peça algo demorado (repita o E2) e aperte o 5 no meio: ele deve parar de ouvir e de trabalhar.",
    "I1": "Ele deve ir direto à aba certa, sem abrir a conversa vazia.",
    "I2": "Ele rola a página sozinho por alguns segundos, cola no Zed e responde em uma frase, sem pedir confirmação.",
    "H1": "Por voz: segure o microfone do app, fale e solte.",
    "H2": "Por texto: escreva e envie.",
    "H3": "Por voz.",
}

def itens():
    return [(i, f) for _, _, lista in BLOCOS for i, f in lista]

def markdown():
    l = ["# Otto: roteiro de testes", "",
         "Diga cada frase como está escrita e espere a resposta aparecer antes da próxima. Tudo é medido sozinho; aqui é só marcar o que deu certo e anotar o que estranhou. No fim, avise o Claude que terminou.", ""]
    for titulo, intro, lista in BLOCOS:
        l += [f"## {titulo}", ""]
        if intro:
            l += [intro, ""]
        for i, f in lista:
            l.append(f"- [ ] **{i}** — “{f}”")
            if i in NOTAS:
                l.append(f"    - {NOTAS[i]}")
        l += ["", "Anotações:", "", ""]
    l += ["## Impressão geral", "", "- O que foi mais lento:", "- O que ele entendeu errado:", "- O que incomodou:", ""]
    return "\n".join(l)

if __name__ == "__main__":
    print(markdown())
