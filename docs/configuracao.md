# Configuração

## Preferências

Ficam em `~/.config/operador/config.json`. Mude pelo ícone do Otto na barra ou no terminal:

```bash
op config                      # mostra tudo
op config silencio_ms 1100     # altera uma
```

| Chave | Padrão | O que faz |
|---|---|---|
| `motor` | `claude` | quem pensa: `claude` (Claude Code) ou `codex` (Codex CLI) |
| `modelo` | `claude-opus-5-6` | modelo do Claude para os pedidos |
| `esforco` | `low` | quanto o modelo raciocina: `low`, `medium`, `high`, `xhigh`, `max` |
| `modelo_codex` | `gpt-6-luna` | modelo quando o motor é o Codex |
| `esforco_codex` | `low` | o mesmo, para o Codex |
| `silencio_ms` | `900` | silêncio que encerra uma fala na escuta contínua (400 a 3000) |
| `enviar_ms` | `450` | espera entre soltar a tecla 8 e enviar (200 a 3000) |
| `confirmar_fechar` | `true` | pergunta antes de fechar uma janela |

Esforço baixo é o que deixa o Otto rápido. Suba só se ele errar tarefas de vários passos.

Pela voz também funciona: "usa o Sonnet", "usa o Opus", "esforço alto", "usa o Codex", "volta pro Claude".

## Teclas

Os atalhos estão em `~/.config/hypr/bindings.lua`, no bloco que o instalador copiou de `config/atalhos.lua`. Os códigos são os do teclado numérico:

| Código | Tecla | Comando |
|---|---|---|
| `code:80` | 8 | `op escuta iniciar` ao apertar, `op escuta parar --enviar 450` ao soltar |
| `code:84` | 5 | `op sessao alternar` |
| `code:81` | 9 | `op mudo` |
| `code:85` e `code:83` | 6 e 4 | `op hud pagina proxima` e `anterior` |
| `code:90` | 0 | `op terminal alternar` |

Sem teclado numérico, troque `code:NN` por uma combinação, por exemplo `"SUPER + F9"`. Para descobrir o código de uma tecla, instale o `wev`, rode-o e aperte-a. O Hyprland recarrega ao salvar; `hyprctl configerrors` mostra erros.

## Apelidos

Quando o ditado troca o nome de um programa, ensine uma vez:

```bash
op apelido zapi whatsapp
op apelidos
```

Ficam em `~/.config/operador/apelidos.json` e valem só para nomes de programas.

## O que o Otto pode fazer

Duas listas decidem, e as duas são arquivos de texto que você pode ler e mudar:

- `sessao/.claude/settings.json`: os comandos do `op` que o modelo pode rodar sem perguntar. Qualquer outro comando é recusado.
- `sessao/CLAUDE.md`: o manual que o modelo segue, com as regras de envio, senha e leitura de tela.

Depois de mudar um dos dois, rode `op terminal reiniciar`.

## Celular

Precisa do Tailscale no computador e no telefone.

```bash
./instalar.sh --celular     # liga o servidor no login
op serve endereco           # mostra o endereço, com o código
```

Compile o aplicativo em `android/` com `./gradlew assembleRelease` e leia o endereço pelo QR code, ou abra o endereço no navegador do telefone. O código no endereço é a única senha: guarde-o como tal. Para trocá-lo, apague `~/.config/operador/celular.codigo` e reinicie o servidor.

## Variáveis de ambiente

| Variável | Para quê |
|---|---|
| `OP_SESSAO` | pasta da sessão, no lugar de `~/.local/share/operador/sessao` |
| `OP_CLAUDE` | caminho do executável do Claude Code |
| `OP_MIC` | microfone a usar na escuta |
| `OP_MONITOR` | monitor que o Otto vê e onde age |
| `OP_ABRIR_COM` | prefixo para abrir programas (padrão `uwsm-app --`) |
| `OP_LETRA` | gerador de letra manuscrita para `op escrever-mao` |
| `OP_TENTACULO_MAX_MIN` | teto, em minutos, de um trabalho em segundo plano |

## Onde ficam as coisas

| Caminho | Conteúdo |
|---|---|
| `~/.config/operador/` | preferências, apelidos e o código do celular |
| `~/.cache/operador/` | estado, capturas de tela, registros de tempo (`tempos.jsonl`) |
| `~/.cache/operador/mesa/` | navegador e cadernos da mesa, separados dos seus |
| `~/.local/share/operador/sessao` | a sessão do Claude Code |

## Desinstalar

Apague o bloco do Otto em `~/.config/hypr/bindings.lua` (e a linha `op serve` em `autostart.lua`, se usou o celular), tire a entrada `pedro.operador` de `~/.config/omarchy/shell.json` e depois:

```bash
rm ~/.local/bin/op ~/.local/share/operador/sessao
rm -r ~/.config/omarchy/plugins/pedro.operador ~/.config/operador ~/.cache/operador
```
