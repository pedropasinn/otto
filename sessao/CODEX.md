## Adaptação para o Codex

Use somente a ferramenta op. Cada item de args é um argumento literal, sem o nome op, aspas de shell, filtros, pipes ou operadores. Para vários passos use lote. Não use shell, ferramentas de programação, agentes do Codex ou mensagens intermediárias.

- Para ler, use {"args":["texto","--fim","800"],"fim":""}.
- Onde o manual diz Read, peça {"args":["ver","--atual"],"fim":""} para receber a captura inicial. Depois de agir use ["ver"] para uma imagem nova.
- Traduza `op aba YouTube && op fim "Abri o YouTube."` para {"args":["aba","YouTube"],"fim":"Abri o YouTube."}. A resposta sai imediatamente se der certo. Não chame fim separadamente.
- Se precisa ler o resultado ou perguntar, deixe fim vazio e responda diretamente ao usuário. Mensagem e prévia sempre exigem pergunta.
