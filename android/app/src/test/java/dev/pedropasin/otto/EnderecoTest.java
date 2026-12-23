package dev.pedropasin.otto;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class EnderecoTest {
    // Código inventado para o teste; o de verdade fica só no aparelho.
    private static final String COD = "0123456789abcdef0123456789abcdef";
    private static final String BASE = "https://maquina.rede-teste.ts.net/" + COD + "/";

    @Test
    public void aceitaOEnderecoDoOpServe() {
        assertEquals(BASE, Endereco.normalizar(BASE));
        assertEquals(BASE, Endereco.normalizar("  https://Maquina.Rede-Teste.ts.net/" + COD + "  "));
        assertEquals(BASE, Endereco.normalizar("Otto\n" + BASE + "\n"));
        assertEquals(BASE, Endereco.normalizar("https://maquina.rede-teste.ts.net:443/" + COD + "/"));
        assertEquals("https://maquina.rede-teste.ts.net:8443/" + COD + "/", Endereco.normalizar("https://maquina.rede-teste.ts.net:8443/" + COD + "/estado"));
    }

    @Test
    public void recusaOResto() {
        assertNull(Endereco.normalizar(null));
        assertNull(Endereco.normalizar(""));
        assertNull(Endereco.normalizar("http://maquina.rede-teste.ts.net/" + COD + "/"));
        assertNull(Endereco.normalizar("https://maquina.rede-teste.ts.net/"));
        assertNull(Endereco.normalizar("https://maquina.rede-teste.ts.net/curto/"));
        assertNull(Endereco.normalizar("https://maquina.rede-teste.ts.net/" + COD + "xyz/"));
        assertNull(Endereco.normalizar("https://usuario@maquina.rede-teste.ts.net/" + COD + "/"));
        assertNull(Endereco.normalizar("https://maquina.rede-teste.ts.net:99999/" + COD + "/"));
        assertNull(Endereco.normalizar("javascript:alert(1)"));
    }

    @Test
    public void soCarregaDentroDoEndereco() {
        assertTrue(Endereco.dentro(BASE, BASE));
        assertTrue(Endereco.dentro(BASE, BASE + "anexo/00ff00ff00ff00ff"));
        assertFalse(Endereco.dentro(BASE, "https://maquina.rede-teste.ts.net/outro/"));
        assertFalse(Endereco.dentro(BASE, "https://maquina.rede-teste.ts.net.exemplo.com/" + COD + "/"));
        assertFalse(Endereco.dentro(BASE, "https://exemplo.com/"));
        assertFalse(Endereco.dentro(null, BASE));
        assertEquals("https://maquina.rede-teste.ts.net", Endereco.origem(BASE));
        assertEquals("maquina.rede-teste.ts.net", Endereco.semCodigo(BASE));
    }

    @Test
    public void identificadorDeAnexo() {
        assertTrue(Endereco.idDeAnexo("00ff00ff00ff00ff"));
        assertFalse(Endereco.idDeAnexo("00ff00ff00ff00f"));
        assertFalse(Endereco.idDeAnexo("../../x"));
        assertFalse(Endereco.idDeAnexo(null));
    }
}
