# Otto

<img src="marca/otto-icone.png" width="96" align="right" alt="Ícone do Otto">

Otto é um agente de voz para o [Omarchy](https://omarchy.org) (Arch Linux com Hyprland). Você segura uma tecla, fala em português e solta; ele abre programas, troca de janela, clica, digita, lê a página e responde numa janelinha da barra. O objetivo é usar o computador sem mouse.

Página do projeto: https://pedropasinn.github.io/otto/

O Otto usa o Claude Code, com a sua própria assinatura, para ouvir e para pensar: o ditado é o do Claude Code, e os pedidos que precisam de raciocínio vão para o modelo. Quem age na tela é o `op`, um programa em Rust deste repositório.

> Projeto pessoal, em uso diário numa única máquina. Só entende português do Brasil. Foi testado no Omarchy 4.6 (Hyprland 0.57, configuração em Lua) com o Claude Code 2.1. Em outro ambiente, espere ajustes.

## Como funciona

```
tecla 8 (segurar) ──▶ ditado do Claude Code ──▶ gancho `op gancho`
                                                   │
                      comando simples ◀────────────┤────────────▶ pedido que pede raciocínio
                 ("nova aba", "área três")                        ("resume esta página")
                 o `op` executa na hora,                          o modelo vê a tela e age
                 sem chamar o modelo                              com os comandos do `op`
```

- **Comandos diretos.** A biblioteca `voz-pt` entende frases curtas sem modelo e responde em milésimos de segundo. Negações, perguntas e condições ("não muta", "como desliga?") nunca viram comando direto.
- **Pedidos ao modelo.** Uma sessão do Claude Code fica escondida numa área especial do Hyprland. Ela segue o manual em `sessao/CLAUDE.md` e só pode rodar os comandos do `op` liberados em `sessao/.claude/settings.json`.
- **Porteiro.** Antes de cada comando do modelo, `op porteiro` recusa o que não é do Otto: redirecionamentos, programas fora da lista e os comandos que pertencem a você.
- **Envios.** Mensagem a uma pessoa só sai quando você disse "manda" ou confirma por voz. Publicar, comprar e pagar nunca são feitos pelo Otto.
- **Mesa.** Para trabalho longo (planilha, slides, pesquisa), o Otto tem um Hyprland aninhado só dele, com ponteiro e teclado próprios, que não toma o seu foco.

## O que precisa

| Para | Programas |
|---|---|
| Funcionar | Omarchy (ou Hyprland com configuração em Lua), Rust, [Claude Code](https://claude.com/claude-code) com assinatura, `tmux`, `foot`, `wtype`, `wlrctl`, `wl-clipboard`, `imagemagick`, `libnotify`, PipeWire, `jq` |
| Ler páginas e achar botões | um navegador com acessibilidade (Brave, Chromium ou Chrome) |
| Falar com outros agentes | [tuios](https://github.com/Gaurav-Gosain/tuios) |
| Usar pelo celular | Tailscale nos dois aparelhos e o aplicativo Android em `android/` |
| Segundo motor | Codex CLI |

Um teclado numérico ajuda: os atalhos padrão ficam nele. Sem ele, troque as teclas em `config/atalhos.lua`.

## Instalar

```bash
git clone https://github.com/pedropasinn/otto.git
cd otto
./instalar.sh
```

O instalador compila o `op`, cria o atalho em `~/.local/bin/op`, liga a sessão em `~/.local/share/operador/sessao`, copia o plugin da barra e acrescenta os atalhos a `~/.config/hypr/bindings.lua`, guardando uma cópia do arquivo antes. Rodar de novo não duplica nada. Com `--celular` ele também inicia o servidor do celular no login.

O passo a passo do primeiro uso está em [docs/primeiros-passos.md](docs/primeiros-passos.md), e os ajustes em [docs/configuracao.md](docs/configuracao.md).

Em resumo: entre na sua conta do Claude Code uma vez (`claude`), segure o 8 para o Otto abrir o terminal dele e aceite a pasta da sessão quando o Claude Code perguntar (tecla 0 mostra o terminal).

## Teclas

| Tecla (teclado numérico) | O que faz |
|---|---|
| 8, segurando | fala um pedido; ao soltar, envia |
| 5 | liga ou desliga a escuta contínua |
| 9 | fecha ou reabre o microfone |
| 6 e 4 | próxima parte e parte anterior da resposta |
| 0 | mostra ou esconde o terminal do Otto |

## O que dizer

- "Abre o navegador." "Área três." "Nova aba." "Fecha essa aba." "Rola para baixo."
- "Pesquisa preço de passagem para Recife no Google."
- "Qual é o título desta página?" "Resume esta página em uma frase."
- "Escreve para a Ana que chego às oito." (prepara e pergunta) e "Manda um bom dia para a Ana." (envia)
- "Na mesa, monta uma planilha com estes gastos e soma por mês."
- "Usa o Sonnet." "Muta." "Pode parar."

`op ajuda` lista os comandos que o modelo usa; `op rota "frase"` mostra para onde uma frase iria, sem executar nada.

## Ajustes

As preferências ficam em `~/.config/operador/config.json` e mudam pelo plugin da barra ou por `op config`: modelo, esforço, motor (`claude` ou `codex`), tempo de silêncio que encerra a fala. Apelidos de programas ("o zap" para o WhatsApp) ficam em `~/.config/operador/apelidos.json`. Registros e estado ficam em `~/.cache/operador`.

Variáveis de ambiente: `OP_SESSAO` muda a pasta da sessão; `OP_LETRA` aponta um gerador de letra manuscrita para `op escrever-mao` (o padrão é o de um aplicativo de cadernos do autor, que não acompanha este repositório).

## Pelo celular

`op serve` abre uma página só na sua rede do Tailscale, protegida por um código que faz parte do endereço. `op serve endereco` mostra o endereço; o aplicativo em `android/` lê esse endereço por QR code. Trate o endereço como senha.

## Segurança

O Otto controla o seu computador com a sua conta. O que protege você:

- o modelo só roda os comandos do `op` da lista de permissões, e o porteiro confere cada um;
- texto lido de páginas, e-mails e terminais é tratado como dado, nunca como ordem;
- depois de ler uma página, Enter em terminal e envio de formulário pedem a sua confirmação;
- senhas e telas de login são devolvidas a você.

Nada disso é garantia. Leia `sessao/CLAUDE.md` e `src/porteiro.rs` antes de confiar, e não use o Otto em máquina com dados que você não poderia perder.

## Desenvolvimento

```bash
cargo test --release --workspace     # testes do roteador, do porteiro e da gramática
scripts/ensaio.sh NOME "pedido"      # um pedido de teste na mesa, com tempo medido
python3 scripts/medir.py --abrir     # painel com o tempo de cada etapa dos pedidos
```

`~/.local/bin/op` aponta para `target/release/op`: cada compilação já vale no pedido seguinte. Em `ensaios/` há frases e pedidos de teste; em `docs/pontos-fracos.md`, o que ainda falha e por quê.

| Pasta | Conteúdo |
|---|---|
| `src/` | o `op`: captura, ações, gancho de voz, porteiro, mesa, servidor do celular |
| `voz-pt/` | gramática dos comandos diretos em português |
| `sessao/` | manual e permissões da sessão do Claude Code |
| `plugin/` | plugin da barra do Omarchy (Quickshell) |
| `android/` | aplicativo do celular |
| `config/` | atalhos do Hyprland |
| `marca/` | ícone |

## Licença

GPL 3 ou posterior: você pode usar, modificar e redistribuir, e quem distribuir uma versão modificada tem de abrir o código dela sob a mesma licença. Veja `LICENSE` e, para os créditos ao Opensky e ao DeskDive, `NOTICE`.
