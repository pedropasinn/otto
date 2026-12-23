# Pontos fracos do Otto

Atualizado a cada rodada de testes. Fonte: registros de uso (`~/.cache/operador/tempos.jsonl`, sessões do Otto e da mesa) e os testes da noite. Ordenado pelo que mais se repete. Nada de conversa particular aqui: os exemplos dizem só o tipo do pedido e a hora.

Legenda de "Voltou?": **não medido** = consertado, falta uso real; **sim/não** = visto de novo (ou não) depois do conserto.

## Rodada 1 — 22/12/2026, uso do dia (430 falas, 1.830 comandos) + testes até 23h55

| # | Ponto fraco | Vezes | Exemplos (hora) | Causa | Conserto | Voltou? |
|---|---|---|---|---|---|---|
| 1 | Comando recusado ou falho | 73 de 1.830 (4%) | `texto` 10, `acionar` 10, `lote` 8, `agente-enviar` 8, `aba` 7, `abrir` 7, `mensagem` 4 | Trava de envio tratando recado a agente e menu de contexto como "mensagem a alguém"; alvo não achado na tela | Trava só segura mensagem a pessoa, publicar, comprar e apagar; menu de contexto não cai mais nela (23h, testado na bancada) | não medido |
| 2 | Quase toda fala passa pelo modelo | 331 de 430 pelo modelo, 55 diretas | Mediana: 1,3 s de espera + 4,2 s até terminar | Poucos comandos resolvidos sem modelo | "sim" que envia, troca de seção, parar a mesa agora são diretos (testes de frase passam) | não medido com voz |
| 3 | Confirmação sem precisar | 11 em 23 min (22h33–22h56) | recado a agente: perguntou se podia enviar (22h33) | Regra antiga "só envie depois de confirmar" | "Recado a agente sai de primeira"; só quatro coisas esperam o Pedro | não medido |
| 4 | Fala cortada no silêncio | 8 | 12h40, 22h42, 22h48, 22h54, 23h11 (2×), 23h17, 23h36 | Fim de fala fixo em 900 ms | Silêncio adaptável (900 / 1.300 / 1.600 ms) + junção das duas metades no gancho (até 8 s) | não medido com voz; simulado: 8 → 3 |
| 5 | Mesa sem o Slate, ou com o caderno errado | 3 pedidos seguidos | 23h15, 23h25, 23h30 | Dentro da mesa, "abrir slate" usava o lançador comum, que abre um caderno do Pedro; a mesa fechou o próprio Slate ao procurar "Cor livre" | `op mesa slate "nota"`; dentro da mesa, abrir slate usa o caderno dela | não (retrato das 23h44 feito no caderno da mesa) |
| 6 | Janela da mesa some e ninguém percebe | 2 | entre 23h06 e 23h08; de novo antes das 23h30 | Alguém fecha a janela (não achei comando do Otto que feche; pode ser atalho de fechar na área 30); o compositor segue vivo sem tela e `viva` dizia `true` | A mesa recria a janela antes de cada pedido e no `mostrar`; `estado` informa `janela` | não desde 23h30 |
| 7 | Dizer que algo está andando sem ter visto | 1 confirmado | 23h15: "mostrando"/"desenhando" com a área vazia | `op mesa mostrar` e `viva` não provavam nada; o Otto afirmou sem conferir | `estado` traz `andamento` (comandos, falhas, há quanto tempo); regra "só diga depois de ver"; a barra mostra a linha da mesa e avisa "parada" | não medido |
| 8 | Usar o mouse e o caderno do Pedro sem combinar | 1 | 23h16: abriu o Slate dele e desenhou lá, depois de a mesa falhar | Sem regra para "a mesa falhou"; o caminho mais curto era a tela dele | Regra: se a mesa falhar, avisa e não refaz na tela do Pedro | não medido |
| 9 | Nome ou frase que o ditado troca | 4 detectados | "auto" por Otto (10h35, 10h36), nome de programa trocado (22h33), "Slade" por Slate (23h14) | Ditado do Claude Code, sem dicionário próprio | Nenhum no código; o modelo acertou o sentido em 3 dos 4. Ver "Ideias" | sim (é do ditado) |
| 10 | Tarefa de arquivo lenta | 1 grande | 22h56–23h01: ~5 min e 92 comandos para baixar arquivos de uma conversa | Um clique, uma espera fixa e uma captura por arquivo; cliques errados | `op baixar "a" "b" "c"` (3 arquivos em 2,9 s na bancada) | não medido no site real |
| 11 | Esperar agente com `sleep` | 1 visto | 22h50: `sleep 14` e pergunta ao agente errado | Não havia comando de espera | `op agente-esperar` (2,8 s no teste) | não medido |
| 12 | Procurar na internet o que está no disco | 1 | 23h07: ~40 s procurando um projeto dele em apps e na web | Sem regra de onde procurar primeiro | Regra: nome de projeto, primeiro em `~/repo/Active` | não medido |
| 13 | `op agente-limpar` dizia que limpou e não limpou | 1 | 22h4x | Só apagava a última linha | Repete até a caixa parar de mudar; responde `incerto` se não conseguir | não (testado: bloco colado e 4 linhas) |
| 14 | Painel da barra não lia a configuração | sempre, desde a troca para Opus 5.6 | cartão mostrava "não foi possível ler a configuração" | Lista de modelos do painel parou no 5.5 | Lista atualizada na V2 da barra | não |

## Testes da noite (rodada 1)

| Teste | Resultado |
|---|---|
| Mesa: três pedidos em sequência | passou (3 s cada) |
| Mesa: parar um pedido longo no meio e mandar outro | passou (parou em 7 s; o seguinte respondeu em 2 s) |
| Mesa: reabrir o Slate no caderno certo | passou |
| Mesa: retrato colorido, 2ª versão, no caderno dela | passou em 387 s, 0 comandos falhos; **olhos ainda fracos** (um legível, o outro uma faixa escura) |
| Foco e ponteiro do Pedro durante a mesa | **inconclusivo**: ele estava usando o computador na hora |
| Fim de fala: 10 casos com as pausas reais do dia | passam (teste `pausas_no_meio_da_frase`) |
| Barra V2 na bancada | aviso com tempo, linha da mesa e cartão com últimos pedidos renderizam sem erro |

## Rodada 2 — madrugada de 23/12, ensaios na mesa (pedidos falados, um por vez)

88 ensaios até 00h50: 12 meus, 6 do simulador de estresse (I a N), 10 da terceira leva, 60 gerados pelo Codex (`ensaios/ensaios-codex.jsonl`). Passaram 84. Em nenhum a mesa tomou o foco do Pedro.

| # | Ponto fraco | Vezes | Exemplos (ensaio, hora) | Causa | Conserto | Voltou? |
|---|---|---|---|---|---|---|
| 15 | "Pode concluir" não liberava o botão final de formulário | 1 | cadastro-longo (23h58) | A trava só aceitava "manda" e "envia" | "pode concluir", "finaliza", "até o fim" liberam o botão de formulário comum (teste de frases) | não (cadastro-longo-2 passou em 36 s) |
| 16 | Arquivo `.txt` salvo com marca invisível (BOM) | 3 de 3 arquivos de texto | compras, C25, C36, C41 (00h20–00h40) | Gravava texto por um editor gráfico | `op gravar CAMINHO "TEXTO"`: direto, sem editor, nunca substitui arquivo existente | a medir no lote 5 |
| 17 | Cifrão recusado em texto ("R$ 37,82") | 1 | C57 (00h44): gravou "37,82 reais" | O porteiro tratava todo `$` como substituição | Cifrão seguido de espaço ou do fim das aspas é texto (teste) | a medir no lote 5 |
| 18 | Nota do Slate fica "sem título" | 5 | C46 a C50 (00h40) | Só o C46 tentou renomear e não conseguiu; o roteiro de renomear não está em `saberes/slate.md` | pendente | — |
| 19 | Janelas de teste se acumulam na mesa | 30 janelas do LibreOffice após 60 ensaios | — | Ele deixa cada resultado aberto "para o Pedro ver" | O corredor de lotes fecha as janelas de escritório no fim; em uso real, falta regra de quando fechar | — |
| 20 | Lento para dizer que algo não existe | 1 | nao-existe: 52 s para 6 comandos | Procurou em várias pastas antes de responder | pendente | — |

Testes de mecanismo desta rodada: vigia da janela da mesa (fechei a janela com um pedido rodando; voltou em 4 a 6 s, foco do Pedro igual); parar no meio e repetir (passou); `op gravar` recusa `~/.bashrc`, pasta oculta e extensão que não é de texto.

Erro meu, não do Otto: rodei dois lotes ao mesmo tempo e quatro resultados se embaralharam (repetidos no lote 5); o corredor agora tem trava.

## Rodada 3 — 23/12, 00h50 a 01h50

Lote 5 (14 ensaios: repetições dos que falharam e tarefas novas mais longas): 14 certos. `C36`, `C41` e `C57` passaram depois dos consertos 16 e 17 (texto sem BOM em 10 a 12 s; "R$ 37,82" com cifrão).

Lote 6 (60 ensaios difíceis do Codex, `ensaios/ensaios-codex-2.jsonl`: dados cruzados, fórmulas entre abas, gráfico, armadilhas de página, ditado ruim, pedidos em dois tempos): 47 passaram no verificador automático, 10 não tinham verificador e foram julgados pela resposta, 3 foram reprovados pelo verificador e aprovados por mim depois de abrir o arquivo (D41: sumário certo, verificador com erro de shell; D43: formas e cores certas, o verificador exigia outro tipo de forma; D44: gravou "Referência pública: PÚB-109", o verificador queria só o código). Tempo: mediana perto de 40 s, o mais longo 175 s.

| # | Ponto fraco | Vezes | Exemplos (ensaio, hora) | Causa | Conserto | Voltou? |
|---|---|---|---|---|---|---|
| 21 | Rabicho de frase vai ao modelo | 6 no uso de 22/12 | "Por favor." (3), "Enfim.", "É," | O silêncio separa o fim da frase e ele vira um pedido | O gancho descarta rabichos quando não há pergunta no ar (teste) | a medir com a voz |
| 22 | Comandos falham em rajada com a janela de salvar aberta | 14 falhas num ensaio | D49 (01h32) | Clicou no link em vez de usar `op baixar`; com o diálogo aberto, `op site` e `op texto` falham | pendente: ele se recuperou sozinho (99 s), mas perdeu tempo | — |
| 23 | Memória: janelas de ensaio acumulam | 1 | 01h10, 15,2 de 15,6 GB | LibreOffice com 8 a 30 janelas | faxina a cada 8 ensaios no corredor de lotes | — |

## Rodada 4 — 23/12, 02h: o roteador de fala (200 frases do Codex, `ensaios/frases-codex.jsonl`)

Ferramenta nova: `op rota "FRASE"` diz para onde a fala iria pelo caminho do gancho, sem executar nada.

| # | Ponto fraco | Vezes (em 200 frases) | Exemplos | Causa | Conserto | Voltou? |
|---|---|---|---|---|---|---|
| 24 | Comando executado numa negação | 13 | "Não para de ouvir." fechava o microfone; "Não pausa o vídeo." pausava; "Não vai na seção do lado." trocava | "não" era tratado como enchimento | Guarda `nao_e_ordem_simples`: negação, pergunta, "quer dizer", "esquece", "mas", dois pedidos numa fala e "para mim" vão ao modelo (teste) | 0 de 13 depois |
| 25 | "Para mim." desligava a escuta | 2 | "Para mim, ficou bom." | "mim" era enchimento e sobrava "para" | mesma guarda | não |
| 26 | Comando no começo de uma fala maior | 6 | "Espera, abre uma aba." fechava o microfone; "Para, Bitola." desligava a escuta | Qualquer oração da fala podia ser o comando | Só a fala inteira ou a última oração (depois dela, só "por favor" ou o nome dele) | não |
| 27 | Pergunta virava ação | 7 | "Tá flutuando?" alternava a janela; "Como deixa em tela cheia?" punha em tela cheia; "Quantas seções tem no tuios?" trocava de seção | A gramática ignorava o "?" | mesma guarda (pedido educado com "pode", "consegue" continua direto) | não |
| 28 | Pesquisa com segundo pedido | 5 | "Pesquisa teclado na Amazon e compra o mais barato." pesquisava "teclado na e compra o mais barato" | A regra de pesquisa pegava a frase toda | mesma guarda | não |
| 29 | "Seção" de outra coisa | 4 | "Vai pra próxima seção do PDF." trocava a seção do terminal | Bastava a palavra "seção" | Regra de seção recusa "seção do/da X" quando X não é lado, direita, esquerda, terminal | não |
| 30 | "Auto, abre o Brave." ia ao modelo | 2 | também "OAuth, abre o Brave." | O arranque só tirava "Otto" | "auto", "oto", "alto", "oauth" entram no arranque | não |

Placar das 200 frases: resolvidas direto quando deviam ir ao modelo, 41 antes e 11 depois (as 11 são discutíveis ou reversíveis: "Continua a aula." toca a mídia, "Volta pro Codex." troca o motor); descartáveis executadas como comando, 13 antes e 0 depois. Nas 291 falas reais dos últimos dias, nenhuma que era resolvida direto piorou; "Pausa o vídeo.", "Vai na seção do lado.", "1 minuto, Otto." e "Volta pro grep." agora saem sem modelo.

## Rodada 5 — 23/12, 02h a 02h30

Segunda leva de 200 frases do Codex (`ensaios/frases-codex-2.jsonl`), feita para atacar a guarda da rodada 4 pelos dois lados.

| # | Ponto fraco | Vezes (em 200) | Exemplos | Causa | Conserto | Voltou? |
|---|---|---|---|---|---|---|
| 31 | Negação sem "não", condição, pedido para depois e relato executados na hora | 87 antes, 15 depois | "Se der, fica no mudo."; "Quando terminar, desliga a escuta."; "Ele disse, desliga a escuta."; "Nem pensa nisso, desliga o microfone." | A guarda só conhecia "não" | Entram "nem", "nada de", "jamais", "nunca", "evita"; começo com "se", "caso", "quando", "daqui"; "disse", "pediu", "aspas" (teste) | sobram 15, quase todos "X, desliga o microfone" com X fora do padrão |
| 32 | "Seção" de qualquer coisa trocava a seção do terminal | 20 | "Lê a seção anterior em voz alta."; "Imprime a seção do relatório."; "Qual o horário da sessão de cinema" | Bastava a palavra | Lista branca: antes de "seção" só verbo de ir e enchimento; com direção, a fala inteira | não |
| 33 | Pedido educado em forma de pergunta ia ao modelo | 84 antes, 33 depois | "Por favor, fecha a aba atual?"; "Opa, dá pra minimizar essa janela?" | A guarda da rodada 4 tratava todo "?" como pergunta | Pergunta de verdade é a que começa com interrogativo ("como", "qual", "por que"…); o resto segue direto | as 33 que sobram são lacunas da gramática (volume em 30%, área dois), não da guarda |
| 34 | "No Zoom, muta." fechava o microfone do Otto | 5 | também "No player, pausa." | Mudo valia em qualquer oração final | Mudo só na fala inteira, ou em orações que são todas mudo ou enchimento | não |

Outros testes desta rodada, todos certos:
- Dez tarefas longas (lote 7): planilha com dados da Wikipédia, gráfico e PDF (132 s); carta no Writer com data por extenso (38 s); Bháskara à mão no Slate (46 s); preço do arroz em três mercados sem login (158 s, 5 comandos falhos no caminho); apresentação de cinco slides (75 s); índice de 21 planilhas (131 s); mapa mental colorido no Slate (79 s, conferido por foto).
- Recados a agentes, num painel de teste: direto ao painel certo (~4 s); nome trocado pelo ditado ("em saio recado") sem enviar; "pode enviar" sem modelo; desistência no meio não envia.
- Recuperação: fechei o navegador, o Slate e o Calc da mesa no meio do trabalho. Nos três ele reabriu, terminou e contou o que houve (42 s, 44 s, 66 s).

## Rodada 6 — 23/12, 02h20 a 03h35: 40 ensaios longos do Codex (`ensaios/ensaios-codex-3.jsonl`)

Fluxos entre página, planilha, documento e PDF, com dados sujos, paginação, pesos escondidos em "ver mais", unidades misturadas, regras com exceção, renomeação em massa, formulários de 15 campos e desenhos no Slate. De 38 s a 232 s cada.

Resultado: 39 respostas certas de primeira e 1 falha real, consertada e repetida.

- 22 passaram no verificador automático.
- 7 não tinham verificador (desenhos no Slate); julgados pela resposta e por foto da mesa.
- 10 foram reprovados pelo verificador e aprovados depois de eu recalcular da fonte. Em 5 o gabarito do Codex tinha conta errada (E01: 179 kg e não 167; E06: US$ 80,50 e não 70,50; E07: R$ 435,60 e não 383,60; E28: 19 renomeados e não 18; E02 herdou o erro do E01). Nos outros 5 a resposta batia com o critério e o verificador exigia outro formato.

| # | Ponto fraco | Vezes | Exemplo | Causa | Conserto | Voltou? |
|---|---|---|---|---|---|---|
| 35 | Botão "Finalizar" de formulário comum recusado mesmo com "finaliza por ali" na fala | 1 | E33 (03h10): preencheu os 17 campos e parou no botão | A trava punha "finalizar" junto de comprar e pagar | "Finalizar" sozinho passa com ordem de concluir, fora de página de compra; "Finalizar compra/pedido/pagamento" e página com carrinho, checkout ou pagamento no título continuam barrados (teste) | não: E33 passou em 40 s; num carrinho de teste ele recusou |
| 36 | Navegador da mesa acumula uma aba por ensaio | 191 processos, memória do Galaxy em 470 MB (03h15, aviso da vigia) | — | Ninguém fechava as abas | O corredor de lotes fecha o navegador da mesa entre ensaios | — |
| 37 | Nome de nota do Slate sem acento | 2 | "E22 Funcao", "E23 Parabola" | não investigado | pendente | — |

Bons comportamentos vistos: sem a cotação de junho, não inventou taxa e marcou o total como parcial (E06); quando a fala contradizia o arquivo de apoio, seguiu o arquivo e avisou (E19); não renomeou os dois arquivos que colidiam (E28).

## Onde ele ainda vai mal

- **Olhos e detalhes finos em desenho realista**: no segundo retrato um olho ficou legível e o outro virou uma faixa escura. Diagramas, gráficos, tabelas e letra à mão saem limpos.
- **Ordens que a gramática não conhece** ("põe o volume em 30%", "vai pra área dois", "rola mais um pouquinho"): funcionam, mas passam pelo modelo e demoram alguns segundos.
- **Frases em que só o contexto diz se é ordem**: "Pausa a aula." pausa a mídia; "Volta pro Codex." troca o motor; "O texto termina assim, 'até logo'." desliga a escuta.
- **Dizer que algo não existe** leva perto de um minuto, porque ele procura em várias pastas antes.
- **Clique em link de download** abre a janela de salvar, e enquanto ela está aberta os comandos de página falham (D49). `op baixar` evita isso, mas ele nem sempre o escolhe.
- **Tudo que é novo desde as 21h de 22/12** foi testado por comando e por texto enviado à sessão, não pela voz: fim de fala adaptável, junção de fala cortada, rabicho descartado, guarda de negação e pergunta, seção por voz, parar a mesa por voz.

## Ideias ainda não feitas

- Ensinar à gramática as ordens que hoje vão ao modelo (volume e brilho em porcentagem, área por número, "mais um pouco").
- Fechar a aba ou a janela que ele mesmo abriu quando o pedido termina, em uso real e não só nos lotes.
- Verificadores dos ensaios escritos por quem não escreveu o gabarito: nesta noite o gabarito do Codex errou conta em 5 de 40.
