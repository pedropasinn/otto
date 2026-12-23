package dev.pedropasin.otto;

import android.Manifest;
import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Insets;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Bundle;
import android.text.InputType;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.inputmethod.EditorInfo;
import android.webkit.JavascriptInterface;
import android.webkit.PermissionRequest;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;

/**
 * Casca fina do Otto: uma WebView que abre a página servida pelo `op serve` (HTTPS, dentro
 * do Tailscale). A interface é a página; aqui ficam só o que o navegador não dá: guardar o
 * endereço, repassar o microfone à página, o botão Voltar e abrir anexos em outros apps.
 *
 * Só carrega o endereço configurado. Qualquer outro link abre fora.
 */
public class MainActivity extends Activity {
    private static final String PREFS = "otto", CHAVE = "endereco";
    private static final String ACAO_TROCAR = "dev.pedropasin.otto.TROCAR_ENDERECO";
    private static final int PEDIDO_MIC = 1, PEDIDO_QR = 2;
    private static final long MAX_ANEXO = 26L * 1024 * 1024;

    private FrameLayout raiz;
    private WebView pagina;
    private View painel; // configuração ou erro, por cima da página
    private String base; // https://máquina/CÓDIGO/
    private PermissionRequest micPendente;

    // ---------- ciclo de vida ----------

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        raiz = new FrameLayout(this);
        raiz.setBackgroundColor(getColor(R.color.fundo));
        // A janela vai de borda a borda: o espaço das barras e do teclado vira margem, e a
        // página encolhe quando o teclado abre.
        raiz.setOnApplyWindowInsetsListener((v, insets) -> {
            Insets i = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            v.setPadding(i.left, i.top, i.right, i.bottom);
            return WindowInsets.CONSUMED;
        });
        getWindow().setDecorFitsSystemWindows(false);
        setContentView(raiz);
        getOnBackInvokedDispatcher().registerOnBackInvokedCallback(android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::voltar);
        base = Endereco.normalizar(prefs().getString(CHAVE, null));
        criarPagina();
        if (!tratar(getIntent())) {
            if (base == null) mostrarConfiguracao(null); else carregar();
        }
    }

    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        tratar(intent);
    }

    /** Atalho "Trocar endereço" e Compartilhar → Otto. Devolve true se abriu a configuração. */
    private boolean tratar(Intent intent) {
        if (intent == null) return false;
        if (ACAO_TROCAR.equals(intent.getAction())) { mostrarConfiguracao(null); return true; }
        if (Intent.ACTION_SEND.equals(intent.getAction())) {
            // O endereço recebido só vale depois de o usuário conferir e tocar em Entrar.
            mostrarConfiguracao(Endereco.normalizar(intent.getStringExtra(Intent.EXTRA_TEXT)));
            return true;
        }
        return false;
    }

    @Override protected void onResume() { super.onResume(); pagina.onResume(); }
    @Override protected void onPause() { pagina.onPause(); super.onPause(); }

    @Override protected void onDestroy() {
        raiz.removeView(pagina);
        pagina.destroy();
        super.onDestroy();
    }

    private SharedPreferences prefs() { return getSharedPreferences(PREFS, MODE_PRIVATE); }

    // ---------- a página ----------

    @SuppressLint("SetJavaScriptEnabled")
    private void criarPagina() {
        pagina = new WebView(this);
        pagina.setBackgroundColor(getColor(R.color.fundo));
        pagina.setOverScrollMode(View.OVER_SCROLL_NEVER);
        WebSettings s = pagina.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setGeolocationEnabled(false);
        s.setSupportMultipleWindows(false);
        s.setSupportZoom(false);
        s.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        s.setUserAgentString(s.getUserAgentString() + " OttoApp/0.1");
        pagina.addJavascriptInterface(new Ponte(), "OttoApp");
        pagina.setWebViewClient(new WebViewClient() {
            @Override public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
                if (Endereco.dentro(base, r.getUrl().toString())) return false;
                abrirFora(r.getUrl());
                return true;
            }

            // Nada de fora do endereço configurado é buscado, nem como imagem ou script.
            @Override public WebResourceResponse shouldInterceptRequest(WebView v, WebResourceRequest r) {
                String esquema = r.getUrl().getScheme();
                if ("data".equals(esquema) || "blob".equals(esquema) || Endereco.dentro(base, r.getUrl().toString())) return null;
                return new WebResourceResponse("text/plain", "utf-8", 403, "Fora do Otto", null, new ByteArrayInputStream(new byte[0]));
            }

            @Override public void onReceivedError(WebView v, WebResourceRequest r, WebResourceError e) {
                if (r.isForMainFrame()) mostrarErro("Sem conexão com o computador");
            }

            @Override public void onReceivedHttpError(WebView v, WebResourceRequest r, WebResourceResponse resposta) {
                if (r.isForMainFrame()) mostrarErro("O computador recusou este endereço");
            }
        });
        pagina.setWebChromeClient(new WebChromeClient() {
            // Microfone: só para a origem configurada, e só o áudio.
            @Override public void onPermissionRequest(PermissionRequest pedido) {
                runOnUiThread(() -> {
                    boolean daOrigem = base != null && pedido.getOrigin() != null
                            && Endereco.origem(base).equals(origemDe(pedido.getOrigin()));
                    String[] r = pedido.getResources();
                    boolean soAudio = r.length == 1 && PermissionRequest.RESOURCE_AUDIO_CAPTURE.equals(r[0]);
                    if (!daOrigem || !soAudio) { pedido.deny(); return; }
                    if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
                        pedido.grant(new String[] { PermissionRequest.RESOURCE_AUDIO_CAPTURE });
                    } else {
                        if (micPendente != null) micPendente.deny();
                        micPendente = pedido;
                        requestPermissions(new String[] { Manifest.permission.RECORD_AUDIO }, PEDIDO_MIC);
                    }
                });
            }

            @Override public void onPermissionRequestCanceled(PermissionRequest pedido) {
                if (micPendente == pedido) micPendente = null;
            }
        });
        // O que a página não mostra (PDF) vem como download: se for anexo, abre em outro app.
        pagina.setDownloadListener((url, agente, disposicao, tipo, tamanho) -> {
            if (base != null && url.startsWith(base + "anexo/")) abrirAnexo(url.substring((base + "anexo/").length()));
        });
        raiz.addView(pagina, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
    }

    private static String origemDe(Uri u) {
        String porta = u.getPort() > 0 && u.getPort() != 443 ? ":" + u.getPort() : "";
        return u.getScheme() + "://" + (u.getHost() == null ? "" : u.getHost().toLowerCase(java.util.Locale.ROOT)) + porta;
    }

    private void carregar() {
        tirarPainel();
        pagina.loadUrl(base);
    }

    private void abrirFora(Uri u) {
        String esquema = u.getScheme();
        if (!"https".equals(esquema) && !"http".equals(esquema) && !"mailto".equals(esquema) && !"tel".equals(esquema)) return;
        try { startActivity(new Intent(Intent.ACTION_VIEW, u)); } catch (ActivityNotFoundException e) { aviso("Nenhum aplicativo abre este link"); }
    }

    @Override public void onRequestPermissionsResult(int codigo, String[] permissoes, int[] resultados) {
        if (codigo != PEDIDO_MIC || micPendente == null) return;
        PermissionRequest pedido = micPendente;
        micPendente = null;
        if (resultados.length > 0 && resultados[0] == PackageManager.PERMISSION_GRANTED) {
            pedido.grant(new String[] { PermissionRequest.RESOURCE_AUDIO_CAPTURE });
        } else {
            pedido.deny();
        }
    }

    // ---------- voltar ----------

    /** A página decide primeiro (fechar a folha aberta, voltar à aba Agora); sem mais nada, o app vai para trás. */
    private void voltar() {
        if (painel != null) {
            // Desistir de trocar o endereço volta para a página; nas outras telas o app vai para trás.
            if (base != null && "configuracao".equals(painel.getTag())) {
                if (pagina.getUrl() == null) carregar(); else tirarPainel();
            } else {
                moveTaskToBack(true);
            }
            return;
        }
        pagina.evaluateJavascript("(window.ottoVoltar && window.ottoVoltar()) === true", r -> {
            if (!"true".equals(r)) moveTaskToBack(true);
        });
    }

    // ---------- anexos ----------

    /** O que a página pode pedir ao aplicativo. Só recebe o identificador de um anexo. */
    private final class Ponte {
        @JavascriptInterface public void abrirAnexo(String id) { runOnUiThread(() -> MainActivity.this.abrirAnexo(id)); }
    }

    /** Baixa o anexo do endereço configurado para a pasta privada e o abre em outro aplicativo. */
    private void abrirAnexo(String id) {
        final String daBase = base;
        if (daBase == null || !Endereco.idDeAnexo(id)) return;
        new Thread(() -> {
            HttpURLConnection con = null;
            try {
                con = (HttpURLConnection) new URL(daBase + "anexo/" + id).openConnection();
                con.setConnectTimeout(8000);
                con.setReadTimeout(20000);
                con.setInstanceFollowRedirects(false);
                if (con.getResponseCode() != 200) throw new Exception("o computador não entregou o arquivo");
                String tipo = String.valueOf(con.getContentType());
                String ext = tipo.startsWith("image/png") ? "png" : tipo.startsWith("image/jpeg") ? "jpg" : tipo.startsWith("application/pdf") ? "pdf" : "txt";
                File pasta = AnexoProvider.pasta(this);
                if (!pasta.isDirectory() && !pasta.mkdirs()) throw new Exception("sem espaço para guardar o arquivo");
                File destino = new File(pasta, id + "." + ext);
                long total = 0;
                try (InputStream in = con.getInputStream(); OutputStream out = new FileOutputStream(destino)) {
                    byte[] bloco = new byte[65536];
                    for (int n; (n = in.read(bloco)) > 0; ) {
                        total += n;
                        if (total > MAX_ANEXO) throw new Exception("arquivo grande demais");
                        out.write(bloco, 0, n);
                    }
                }
                Uri uri = AnexoProvider.uri(destino.getName());
                Intent ver = new Intent(Intent.ACTION_VIEW).setDataAndType(uri, AnexoProvider.tipo(destino.getName()))
                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                ver.setClipData(ClipData.newRawUri("anexo", uri));
                runOnUiThread(() -> {
                    try { startActivity(Intent.createChooser(ver, null)); } catch (ActivityNotFoundException e) { aviso("Nenhum aplicativo abre este arquivo"); }
                });
            } catch (Exception e) {
                String m = e.getMessage();
                runOnUiThread(() -> aviso(m == null || m.isEmpty() ? "Não consegui abrir o arquivo" : "Não consegui abrir: " + m));
            } finally {
                if (con != null) con.disconnect();
            }
        }).start();
    }

    private void aviso(String texto) { Toast.makeText(this, texto, Toast.LENGTH_SHORT).show(); }

    // ---------- configuração e erro (telas nativas, simples) ----------

    private int dp(int v) { return Math.round(TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v, getResources().getDisplayMetrics())); }

    private void tirarPainel() {
        if (painel != null) { raiz.removeView(painel); painel = null; }
    }

    private LinearLayout novoPainel(String titulo, String marca) {
        tirarPainel();
        LinearLayout p = new LinearLayout(this);
        p.setOrientation(LinearLayout.VERTICAL);
        p.setGravity(Gravity.BOTTOM); // tudo ao alcance do polegar
        p.setBackgroundColor(getColor(R.color.fundo));
        p.setPadding(dp(20), dp(24), dp(20), dp(24));
        p.setClickable(true);
        p.setTag(marca);
        TextView t = new TextView(this);
        t.setText(titulo);
        t.setTextSize(TypedValue.COMPLEX_UNIT_SP, 20);
        t.setTypeface(Typeface.DEFAULT_BOLD);
        t.setTextColor(getColor(R.color.texto));
        p.addView(t, margem(0, 0, 16));
        painel = p;
        raiz.addView(p, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        return p;
    }

    private LinearLayout.LayoutParams margem(int largura, int cima, int baixo) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(largura == 0 ? ViewGroup.LayoutParams.MATCH_PARENT : largura, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.topMargin = dp(cima);
        lp.bottomMargin = dp(baixo);
        return lp;
    }

    private Button botao(String rotulo, boolean principal, View.OnClickListener ao) {
        Button b = new Button(this);
        b.setText(rotulo);
        b.setAllCaps(false);
        b.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
        b.setTypeface(Typeface.DEFAULT_BOLD);
        b.setStateListAnimator(null);
        b.setMinHeight(dp(52));
        GradientDrawable g = new GradientDrawable();
        g.setCornerRadius(dp(26));
        if (principal) g.setColor(getColor(R.color.botao)); else { g.setColor(getColor(R.color.fundo)); g.setStroke(dp(2), getColor(R.color.borda)); }
        b.setBackground(g);
        b.setTextColor(getColor(principal ? R.color.botao_texto : R.color.texto));
        b.setOnClickListener(ao);
        return b;
    }

    /** Primeira configuração (ou troca): colar, escanear ou receber o endereço, e Entrar. */
    private void mostrarConfiguracao(String sugerido) {
        LinearLayout p = novoPainel("Endereço do Otto", "configuracao");
        EditText campo = new EditText(this);
        campo.setId(View.generateViewId());
        campo.setHint("https://…/código/");
        campo.setSingleLine(true);
        campo.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        campo.setImeOptions(EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
        campo.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
        campo.setTextColor(getColor(R.color.texto));
        campo.setHintTextColor(getColor(R.color.texto_fraco));
        campo.setPadding(dp(16), dp(14), dp(16), dp(14));
        GradientDrawable g = new GradientDrawable();
        g.setCornerRadius(dp(14));
        g.setStroke(dp(1), getColor(R.color.borda));
        campo.setBackground(g);
        if (sugerido != null) campo.setText(sugerido);
        p.addView(campo, margem(0, 0, 12));

        LinearLayout linha = new LinearLayout(this);
        linha.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams metade = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1);
        metade.rightMargin = dp(10);
        linha.addView(botao("Colar", false, v -> {
            ClipboardManager cm = (ClipboardManager) getSystemService(CLIPBOARD_SERVICE);
            ClipData d = cm == null ? null : cm.getPrimaryClip();
            CharSequence t = d != null && d.getItemCount() > 0 ? d.getItemAt(0).coerceToText(this) : null;
            String e = Endereco.normalizar(t == null ? null : t.toString());
            if (e == null) aviso("O que está copiado não é o endereço do Otto"); else campo.setText(e);
        }), metade);
        linha.addView(botao("Ler QR", false, v -> startActivityForResult(new Intent(this, LeitorQr.class), PEDIDO_QR)),
                new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        p.addView(linha, margem(0, 0, 12));

        p.addView(botao("Entrar", true, v -> {
            String e = Endereco.normalizar(campo.getText().toString());
            if (e == null) { aviso("Endereço incompleto: precisa ser https e trazer o código"); return; }
            prefs().edit().putString(CHAVE, e).apply();
            base = e;
            carregar();
        }), margem(0, 0, 0));
        campoDaConfiguracao = campo;
    }

    private EditText campoDaConfiguracao;

    @Override protected void onActivityResult(int pedido, int resultado, Intent dados) {
        super.onActivityResult(pedido, resultado, dados);
        if (pedido == PEDIDO_QR && resultado == RESULT_OK && dados != null && campoDaConfiguracao != null) {
            String e = Endereco.normalizar(dados.getStringExtra(LeitorQr.EXTRA));
            if (e != null) campoDaConfiguracao.setText(e);
        }
    }

    private void mostrarErro(String texto) {
        if (painel != null && "configuracao".equals(painel.getTag())) return;
        LinearLayout p = novoPainel(texto, "erro");
        if (base != null) {
            TextView onde = new TextView(this);
            onde.setText(Endereco.semCodigo(base));
            onde.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
            onde.setTextColor(getColor(R.color.texto_fraco));
            p.addView(onde, margem(0, -8, 20));
        }
        p.addView(botao("Tentar de novo", true, v -> carregar()), margem(0, 0, 12));
        p.addView(botao("Trocar endereço", false, v -> mostrarConfiguracao(null)), margem(0, 0, 0));
    }
}
