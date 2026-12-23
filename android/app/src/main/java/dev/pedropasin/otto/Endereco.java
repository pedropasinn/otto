package dev.pedropasin.otto;

import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * O endereço do Otto: https, um nome de máquina e o código de acesso como única pasta.
 * É o que `op serve endereco` imprime. Nada disso vem embutido no aplicativo.
 */
final class Endereco {
    private static final Pattern FORMA =
            Pattern.compile("https://([A-Za-z0-9](?:[A-Za-z0-9.-]{0,251}[A-Za-z0-9])?)(?::(\\d{1,5}))?/([0-9a-f]{24,64})(?:/|(?![0-9A-Za-z/]))");
    private static final Pattern ANEXO = Pattern.compile("[0-9a-f]{16}");

    private Endereco() {}

    /** Acha o endereço num texto colado, compartilhado ou lido de um QR. Devolve-o com a barra final, ou null. */
    static String normalizar(String bruto) {
        if (bruto == null) return null;
        Matcher m = FORMA.matcher(bruto.trim());
        if (!m.find()) return null;
        String porta = m.group(2);
        if (porta != null && (Integer.parseInt(porta) == 0 || Integer.parseInt(porta) > 65535)) return null;
        return "https://" + m.group(1).toLowerCase(java.util.Locale.ROOT) + (porta == null || porta.equals("443") ? "" : ":" + porta) + "/" + m.group(3) + "/";
    }

    /** `url` está dentro do endereço configurado (mesma origem e mesma pasta do código)? */
    static boolean dentro(String base, String url) {
        return base != null && url != null && url.startsWith(base);
    }

    /** Origem (https://máquina[:porta]) do endereço configurado. */
    static String origem(String base) {
        int barra = base.indexOf('/', "https://".length());
        return barra < 0 ? base : base.substring(0, barra);
    }

    static boolean idDeAnexo(String id) {
        return id != null && ANEXO.matcher(id).matches();
    }

    /** O endereço sem o código, para mostrar na tela. */
    static String semCodigo(String base) {
        return origem(base).substring("https://".length());
    }
}
