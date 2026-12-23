# Slate, escrita à mão e desenho

O Slate é o caderno de tinta do usuário (janela de classe `slate`). Você o opera com cliques, teclado, rolagem e traços do ponteiro. Olhe a tela (`op ver`) antes de começar: a barra de ferramentas pode estar em qualquer lado e as posições mudam com o tamanho da janela.

## Seus comandos de traço

- `op escrever-mao X Y "TEXTO" [--tamanho PX]`: letra de mão a partir do canto de cima à esquerda da linha. Tamanho é a altura da maiúscula: 28 normal, 40 a 48 título, 22 nota pequena. Fórmulas entre cifrões: `"$\\sum_{v \\in V} d(v) = 2|E|$"`. O retorno traz `proxima_linha_y`, `ate_x`, `ate_y` e `linhas`. Uma ideia por linha; some meia entrelinha para separar blocos. A letra não tem trema nem alguns sinais raros: evite ("Konigsberg") ou complete com `op desenhar`.
- `op desenhar '[…]'`: figuras de traço simples, várias de uma vez: `{"linha":[x1,y1,x2,y2]}`, `{"seta":[…]}`, `{"circulo":[x,y,r]}`, `{"elipse":[x,y,rx,ry]}`, `{"retangulo":[x,y,largura,altura]}`, `{"ponto":[x,y,r]}`, `{"caminho":[[x,y],…]}`. Serve para diagramas, grafos, molduras, esquemas. Curva suave pede `caminho` com muitos pontos.
- `op desenhar-imagem ARQUIVO X Y LARGURA`: **desenho realista**. Copia uma foto à mão, com contornos, riscos que seguem a forma e hachura nos escuros (milhares de traços, 2 a 4 minutos). O fundo se desfaz perto das bordas; `--fundo-inteiro` mantém tudo, `--so-contorno` faz só o contorno. A altura sai da proporção da foto; se não couber, o comando diz. Use a cor preta ou grafite e traço fino (ver abaixo).
- `op referencia "ASSUNTO"`: baixa até 4 fotos livres sobre o assunto (palavras em inglês acham mais: `"woman portrait"`, `"golden retriever"`). Olhe cada arquivo com Read e escolha: figura grande e nítida, luz com sombras, fundo simples. No máximo duas buscas por desenho: os acervos limitam quem busca demais. Se não vier nada, abra o navegador, faça uma busca de imagens, abra a imagem escolhida e rode `op referencia --url ENDEREÇO_DO_ARQUIVO`.

- **Colorido (lápis de cor):** o Slate só tem a paleta fixa, então o desenho colorido vai uma cor por vez, e quem troca a cor é você.
  1. `op desenhar-imagem ARQUIVO X Y LARGURA --cores` devolve o plano: até 10 cores, da mais clara à mais escura, cada uma com `nome`, `pagina` (1 a 4) e `posicao` (1 a 8) no painel de cores da caneta.
  2. Para cada cor, na ordem do plano: abra o painel da caneta, vá à página da cor (os pontinhos embaixo da faixa de cores), clique na posição dela, feche o painel no × e rode `op desenhar-imagem ARQUIVO X Y LARGURA --cor NOME`, **com exatamente os mesmos ARQUIVO, X, Y e LARGURA** do plano. O retorno traz `proxima`, a cor seguinte.
  3. O preto vem por último e faz os contornos e as sombras. Use Lápis ou Caneta fina (espessura 8 a 12) para as cores e confira com `op ver` depois da primeira cor e no fim.
  São 2 a 3 vezes mais traços que o desenho a lápis; conte uns 2 a 4 minutos. Se ele pedir "colorido", "com cor", "lápis de cor", é este caminho; sem isso, faça a lápis.

Pedido de desenho realista ("um cachorro realista", "uma mulher", "retrato de…"): `op referencia`, escolher a foto, preparar o Slate (nota nova, lápis fino, preto, janela grande), `op desenhar-imagem`, conferir com `op ver`. Não tente realismo inventando coordenadas em `op desenhar`: sai um boneco de linhas retas. `op desenhar` é para o que é esquema; por cima de um desenho por foto ele serve para assinatura, legenda ou um detalhe.

## Antes de traçar no Slate

- **Lápis fino para sombreado:** clique na caneta; se o painel não abrir, clique de novo. Escolha "Lápis" e baixe a espessura para 6 a 8 (botão "−" ou arrastando o controle). Feche o painel no ×: tocar na folha para fechar já risca. Para escrita e diagramas, "Caneta" com espessura por volta de 30.
- **Cores:** as bolinhas da barra são as cores rápidas; a amostra abre o painel com 8 cores por página e 4 páginas (vivas, escuras, médias, claras). Não há cor livre, balde nem camadas.
- **Quanto maior a janela, mais detalhe cabe.** Deixe o Slate em tela cheia e use a maior LARGURA que couber na folha visível.
- **Planeje o espaço:** margens de uns 50 px da borda da folha, nada embaixo das barras. Calcule as posições pelos retornos; confira com `op ver` no fim de cada bloco, não a cada linha.

## O que o Slate oferece

- **Início:** "+" redondo embaixo à direita, espere o menu, "Nova nota". A nota abre com o título selecionado: digite o nome e Enter. Um clique num cartão abre a nota.
- **Barra da nota:** Caneta, Marca-texto, Borracha, Laço, Texto (teclado), Formas, cores, Desfazer, Refazer. Clicar na ferramenta ativa abre o painel dela.
- **Canetas:** Caneta (largura constante), Tinteiro e Pincel (afinam nas pontas), Lápis (grafite, levemente translúcido), Caligrafia (largura muda com a direção). Estrela guarda a combinação como favorita.
- **Marca-texto:** translúcido, 8 cores. **Borracha:** "traço inteiro" ou "precisão"; apaga só traços. **Laço:** contornar seleciona; arrastar dentro move, cantos redimensionam, Delete apaga; o menu da seleção recolore e engrossa ou afina.
- **Texto:** clicar na folha cria caixa de texto digitado; Esc encerra. **Formas:** desenhe a forma e ela se endireita (reta, elipse, polígono).
- **Menu ⋮:** Renomear, Exportar PDF, Exportar esta folha (PNG e SVG), Fundo da página (liso, pautado, quadriculado, pontilhado, Cornell, isométrico), Cor da folha, Modo concentração, Régua, Laser, Configurações.
- **Páginas:** desenhar na última folha cria outra depois dela; o "+" abaixo da última também. O painel lateral (botão ao lado do início) mostra miniaturas; segurar uma miniatura abre adicionar, duplicar, mover e apagar página.
- **Teclas:** `ctrl+z` desfaz, `ctrl+shift+z` refaz, `ctrl+0` zoom 100%, `ctrl++`/`ctrl+-` zoom, PageUp/PageDown rolam quase uma tela, Home vai ao topo, End ao fim, F11 concentração, `ctrl+tab` troca de aba. Prefira PageDown/PageUp/Home/End a `op rolar`: a roda anda uns 30 px por passo.
- **Gravação:** automática, uns 5 s depois de cada mudança. Não há botão de salvar.

## O que estraga o trabalho

- **Zigue-zague apaga:** um traço único de caneta com quatro ou mais idas e voltas apaga o que está embaixo. Hachura sempre com traços separados (os seus comandos já fazem assim).
- **Parar antes de soltar endireita o traço** em reta ou elipse. Os comandos soltam logo; não segure.
- **Esc na tela inicial sem nota aberta fecha o Slate.** Não aperte Esc lá.
- **Clique parado na folha não faz ponto**, mas um clique para "fechar painel" seguido de movimento risca. Feche painéis no ×.
- **Delete com seleção de laço ativa apaga sem perguntar** (`ctrl+z` recupera).
- **As preferências são as do usuário.** Tipo de caneta, espessura e cor que você trocar ficam valendo para ele: ao terminar, volte para Caneta, espessura 30, preto, a menos que ele tenha pedido outra coisa.
- **Não use** "Nota" e "Σ" do menu de seleção nem "Gravar áudio": acionam outros agentes e o microfone.
- Dê nome à nota que criar e não deixe notas vazias para trás.
