package dev.pedropasin.otto;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.hardware.Camera;
import android.os.Bundle;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.widget.Toast;

import com.google.zxing.BinaryBitmap;
import com.google.zxing.PlanarYUVLuminanceSource;
import com.google.zxing.Result;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;

import java.util.List;

/**
 * Lê o QR do endereço (o de ~/.cache/operador/celular-qr.png) com a câmera de trás. Usa a
 * API antiga de câmera, que é curta e basta para isto; só devolve um endereço válido do Otto.
 */
@SuppressWarnings("deprecation")
public class LeitorQr extends Activity implements SurfaceHolder.Callback, Camera.PreviewCallback {
    static final String EXTRA = "endereco";
    private Camera camera;
    private SurfaceView visao;
    private volatile boolean lendo = false, pronto = false;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        visao = new SurfaceView(this);
        setContentView(visao);
        visao.getHolder().addCallback(this);
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[] { Manifest.permission.CAMERA }, 1);
        }
    }

    @Override public void onRequestPermissionsResult(int codigo, String[] p, int[] r) {
        if (r.length > 0 && r[0] == PackageManager.PERMISSION_GRANTED) abrir(visao.getHolder());
        else { Toast.makeText(this, "Sem permissão para a câmera", Toast.LENGTH_SHORT).show(); finish(); }
    }

    private void abrir(SurfaceHolder holder) {
        if (camera != null || holder.getSurface() == null || !holder.getSurface().isValid()) return;
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) return;
        try {
            camera = Camera.open();
            if (camera == null) throw new RuntimeException("sem câmera traseira");
            Camera.Parameters p = camera.getParameters();
            List<String> focos = p.getSupportedFocusModes();
            if (focos != null && focos.contains(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE)) {
                p.setFocusMode(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE);
                camera.setParameters(p);
            }
            camera.setDisplayOrientation(90);
            camera.setPreviewDisplay(holder);
            camera.startPreview();
            camera.setOneShotPreviewCallback(this);
        } catch (Exception e) {
            Toast.makeText(this, "Não consegui abrir a câmera", Toast.LENGTH_SHORT).show();
            finish();
        }
    }

    private void fechar() {
        if (camera == null) return;
        try { camera.setPreviewCallback(null); camera.stopPreview(); } catch (Exception e) { /* já parada */ }
        camera.release();
        camera = null;
    }

    @Override public void onPreviewFrame(final byte[] dados, final Camera c) {
        if (lendo || pronto || dados == null) return;
        final Camera.Size t;
        try { t = c.getParameters().getPreviewSize(); } catch (Exception e) { return; }
        lendo = true;
        new Thread(() -> {
            String achado = null;
            try {
                PlanarYUVLuminanceSource fonte = new PlanarYUVLuminanceSource(dados, t.width, t.height, 0, 0, t.width, t.height, false);
                Result r = new QRCodeReader().decode(new BinaryBitmap(new HybridBinarizer(fonte)));
                achado = Endereco.normalizar(r.getText());
            } catch (Exception e) { /* sem QR neste quadro */ }
            final String endereco = achado;
            runOnUiThread(() -> {
                lendo = false;
                if (endereco != null && !pronto) {
                    pronto = true;
                    setResult(RESULT_OK, new Intent().putExtra(EXTRA, endereco));
                    finish();
                } else if (camera != null && !pronto) {
                    try { camera.setOneShotPreviewCallback(LeitorQr.this); } catch (Exception e) { /* câmera fechada */ }
                }
            });
        }).start();
    }

    @Override public void surfaceCreated(SurfaceHolder h) { abrir(h); }
    @Override public void surfaceChanged(SurfaceHolder h, int f, int w, int a) {}
    @Override public void surfaceDestroyed(SurfaceHolder h) { fechar(); }
    @Override protected void onPause() { super.onPause(); fechar(); }
    @Override protected void onResume() { super.onResume(); if (visao != null) abrir(visao.getHolder()); }
}
