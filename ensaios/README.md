# Ensaios

Material de teste gerado com o Codex e usado para medir o Otto sem a voz de uma pessoa.

- `frases-codex*.jsonl`: frases ditadas, com a rota esperada (`direto`, `modelo` ou `descartar`). Confira uma frase com `op rota "frase"`; nada é executado.
- `ensaios-codex*.jsonl`: pedidos longos para a mesa, cada um com os comandos que preparam os arquivos e os que conferem o resultado. Rode um com `scripts/ensaio.sh NOME "pedido"` ou um arquivo inteiro com `scripts/ensaio-lote.sh`.
- `paginas-de-teste/`: páginas locais usadas pelos pedidos de formulário e de arrastar.

Os gabaritos não são confiáveis sozinhos: na leva de 40 pedidos longos, o verificador reprovou 11 e só 1 era falha real; em 5 a conta do gabarito estava errada e em 5 ele só exigia outro formato. Reprovação pede conferência contra os dados de origem.
