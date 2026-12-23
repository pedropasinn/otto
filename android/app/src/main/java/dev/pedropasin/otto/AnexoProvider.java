package dev.pedropasin.otto;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;

import java.io.File;
import java.io.FileNotFoundException;
import java.util.regex.Pattern;

/**
 * Entrega a outro aplicativo (leitor de PDF, galeria) um anexo já baixado para a pasta
 * privada do Otto. Só leitura, só por permissão dada na hora de abrir, e só arquivos com
 * nome no formato dos anexos.
 */
public class AnexoProvider extends ContentProvider {
    static final String AUTORIDADE = "dev.pedropasin.otto.anexos";
    private static final Pattern NOME = Pattern.compile("[0-9a-f]{16}\\.(png|jpg|pdf|md|txt)");

    static File pasta(Context c) {
        return new File(c.getCacheDir(), "anexos");
    }

    static Uri uri(String nome) {
        return new Uri.Builder().scheme("content").authority(AUTORIDADE).appendPath(nome).build();
    }

    static String tipo(String nome) {
        if (nome.endsWith(".png")) return "image/png";
        if (nome.endsWith(".jpg")) return "image/jpeg";
        if (nome.endsWith(".pdf")) return "application/pdf";
        return "text/plain";
    }

    private File arquivo(Uri uri) throws FileNotFoundException {
        String nome = uri.getLastPathSegment();
        if (nome == null || uri.getPathSegments().size() != 1 || !NOME.matcher(nome).matches()) throw new FileNotFoundException();
        File f = new File(pasta(getContext()), nome);
        if (!f.isFile()) throw new FileNotFoundException();
        return f;
    }

    @Override public boolean onCreate() { return true; }

    @Override public String getType(Uri uri) {
        String nome = uri.getLastPathSegment();
        return nome == null ? null : tipo(nome);
    }

    @Override public ParcelFileDescriptor openFile(Uri uri, String modo) throws FileNotFoundException {
        if (!"r".equals(modo)) throw new FileNotFoundException();
        return ParcelFileDescriptor.open(arquivo(uri), ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override public Cursor query(Uri uri, String[] colunas, String selecao, String[] args, String ordem) {
        File f;
        try { f = arquivo(uri); } catch (FileNotFoundException e) { return null; }
        if (colunas == null) colunas = new String[] { OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE };
        Object[] linha = new Object[colunas.length];
        for (int i = 0; i < colunas.length; i++) {
            if (OpenableColumns.DISPLAY_NAME.equals(colunas[i])) linha[i] = "otto-" + f.getName();
            else if (OpenableColumns.SIZE.equals(colunas[i])) linha[i] = f.length();
        }
        MatrixCursor c = new MatrixCursor(colunas, 1);
        c.addRow(linha);
        return c;
    }

    @Override public Uri insert(Uri uri, ContentValues v) { return null; }
    @Override public int delete(Uri uri, String s, String[] a) { return 0; }
    @Override public int update(Uri uri, ContentValues v, String s, String[] a) { return 0; }
}
