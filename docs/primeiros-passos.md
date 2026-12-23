# Primeiros passos

Quinze minutos, da instalação ao primeiro pedido longo. Cada passo diz o que fazer, o que deve acontecer e o que olhar se não acontecer.

## 1. Instale

```bash
git clone https://github.com/pedropasinn/otto.git
cd otto
./instalar.sh
```

**Deve acontecer:** o instalador lista o que fez (programa, sessão, plugin da barra, atalhos) e termina com "Pronto". O ícone do Otto aparece na barra do Omarchy.

**Se não:** ele para na primeira coisa que falta e diz o nome do programa. Instale e rode de novo; nada é duplicado.

## 2. Entre no Claude Code

Rode `claude` num terminal, entre na sua conta e saia. O Otto usa essa conta para ouvir e para pensar; sem ela, nada funciona.

## 3. Abra o Otto pela primeira vez

Segure a tecla **8** do teclado numérico por um instante e solte.

**Deve acontecer:** um aviso "Abrindo o operador". O Otto abre um terminal escondido com o Claude Code dentro.

Agora aperte **0**: o terminal aparece. Na primeira vez o Claude Code pergunta se você confia na pasta da sessão. Aceite e aperte **0** de novo para esconder.

**Se não:** rode `op escuta iniciar` num terminal e leia o erro. O mais comum é o `claude` não estar no caminho dos programas.

## 4. O primeiro comando

Segure o **8**, diga **"abre o navegador"** e solte.

**Deve acontecer:** o navegador abre em menos de um segundo, sem o modelo ser chamado. A barra mostra o que o Otto ouviu e o que fez.

Experimente em seguida, sempre segurando o 8:

| Diga | O que acontece |
|---|---|
| "Nova aba." | abre uma aba no navegador em foco |
| "Área três." | vai para a área de trabalho 3 |
| "Volta pro navegador." | foca a janela do navegador |
| "Rola para baixo." | rola a página |
| "Aumenta o volume." | sobe o som |
| "Digita bom dia a todos." | escreve o texto onde o cursor está |
| "Pesquisa receita de pão no Google." | abre a busca numa aba nova |

Esses são os **comandos diretos**: frases curtas que o Otto entende sem modelo. Se uma frase não é reconhecida, ela vai para o modelo, que demora alguns segundos mas entende quase tudo.

## 5. O primeiro pedido ao modelo

Abra um artigo qualquer no navegador. Segure o **8** e diga **"qual é o título desta página?"**.

**Deve acontecer:** em alguns segundos a resposta aparece na janelinha da barra. Respostas longas vêm em partes: **6** mostra a próxima, **4** a anterior.

Agora algo com ação: **"entra no YouTube e procura um vídeo sobre café"**. O Otto vê a tela, clica e digita por você.

## 6. Conversa contínua

Aperte **5**. O microfone fica aberto e você fala sem segurar nada; cada pausa encerra um pedido.

- **9** fecha e reabre o microfone (ou diga "muta").
- **5** de novo desliga (ou diga "pode parar").

Com a escuta ligada, o Otto ignora murmúrios e restos de frase. Negações e perguntas nunca viram comando: "não fecha essa aba" não fecha nada.

## 7. Mensagens

O Otto distingue dois verbos:

- **"Escreve para a Ana que chego às oito."** Ele deixa o texto pronto na conversa e pergunta "Envio para Ana?". Responda "envia" ou "não, muda o final".
- **"Manda um bom dia para a Ana."** Ele envia direto, porque você mandou.

Antes de enviar ele confere, pelo nome na tela, se a conversa aberta é a da pessoa certa. Publicar, comprar e pagar ele nunca faz: prepara e devolve para você.

## 8. Trabalho longo na mesa

Para tarefas de vários minutos, peça **na mesa**:

> "Na mesa, monta uma planilha com os gastos desta página e soma por mês."

A mesa é uma área de trabalho só do Otto, com ponteiro e teclado próprios. Ele trabalha lá enquanto você continua no seu, e avisa quando termina. `op mesa estado` mostra o andamento; a janela da mesa pode ser aberta para assistir.

## 9. Se algo der errado

| O que você vê | O que fazer |
|---|---|
| Nada acontece ao segurar o 8 | aperte 0 e veja se o Claude Code está aberto e logado |
| Ele ouviu errado o nome de um programa | `op apelido ERRADA CERTA`, por exemplo `op apelido zapi whatsapp` |
| Um comando simples foi para o modelo | `op rota "a frase"` mostra para onde ela vai e por quê |
| Ele parou no meio | diga "continua" ou repita o pedido; ele vê a tela de novo |
| Quer parar tudo agora | aperte 9 e, se preciso, `op pausar`; `op retomar` libera |
| O terminal dele travou | `op terminal reiniciar` |

O próximo passo é [configuracao.md](configuracao.md): modelo, tempo de silêncio, teclas e celular.
