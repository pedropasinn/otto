-- Otto: controle do computador por voz (teclado numérico).
-- 8 (segurar): falar um pedido. 5: escuta contínua liga/desliga. 9: mudo.
-- 6 e 4: próxima parte e parte anterior da resposta. 0: mostra ou esconde o terminal do Otto.
local op = os.getenv("HOME") .. "/.local/bin/op"
o.bind_hold("code:80", "Otto: falar (segurar)", op .. " escuta iniciar", "Otto: enviar", op .. " escuta parar --enviar 450")
o.bind("code:84", "Otto: escuta contínua", op .. " sessao alternar")
o.bind("code:85", "Otto: próxima parte da resposta", op .. " hud pagina proxima")
o.bind("code:83", "Otto: parte anterior da resposta", op .. " hud pagina anterior")
o.bind("code:81", "Otto: mudo", op .. " mudo")
o.bind("code:90", "Otto: mostrar ou esconder", op .. " terminal alternar")
