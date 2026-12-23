"""Exercita a leitura mista sem acessar o histórico do usuário."""
import json
import tempfile
import unittest
from unittest.mock import patch

import medir


class Rodadas(unittest.TestCase):
    def test_separa_os_motores_e_o_fim(self):
        marcas = [
            (100, "tecla_soltou", {}),
            (550, "enter", {}),
            (800, "gancho", dict(destino="modelo", frase="teste", motor="codex", pedido="a", dur=20)),
            (810, "gancho", dict(destino="modelo", frase="outro", dur=10)),
            (840, "op", dict(cmd="ver", pedido="a", dur=15)),
            (900, "codex_uso", dict(pedido="a", cmd="op abas")),
            (930, "codex_res", dict(pedido="a")),
            (980, "codex_uso", dict(pedido="a", cmd="op aba Exemplo")),
            (1030, "codex_res", dict(pedido="a")),
            (1040, "resposta", dict(pedido="a", estado="pronto", motor="codex", via="fim", texto="Abri.")),
            (1060, "resposta", dict(estado="pronto")),
        ]
        with tempfile.TemporaryDirectory() as pasta, patch.object(medir, "CACHE", pasta + "/"):
            with open(medir.CACHE + "tempos.jsonl", "w", encoding="utf-8") as f:
                for ms, ev, outros in marcas:
                    print(json.dumps(dict(ms=ms, ev=ev, **outros)), file=f)
                f.write('{"ms":')
            a, b = medir.medidos([dict(t0=811, ev=[("txt", 1000, "Claude")])])
        self.assertEqual(a["total"], 940)
        self.assertEqual(a["e"], dict(espera=450, entrega=250, gancho=20, primeiro=80,
                                     comandos=80, entre=50, final=0, exibir=10))
        self.assertTrue(a["fim"])
        self.assertEqual(len(a["cmds"]), 2)
        self.assertEqual(a["resposta"], "Abri.")
        self.assertEqual((b["resposta"], b["total"], b["ops"]), ("Claude", 250, []))
        self.assertEqual(len(medir.resumo([a, b])), 2)

    def test_sem_resposta_nao_vira_recorde(self):
        p = {"motor": "codex", "destino": "modelo", "cmds": []}
        medir.rodadas_codex(p, [], 100)
        self.assertFalse(p["completo"])
        self.assertEqual(medir.resumo([p]), [])


if __name__ == "__main__":
    unittest.main()
