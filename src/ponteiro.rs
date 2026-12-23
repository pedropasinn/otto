//! Ponteiro virtual próprio (protocolo wlr-virtual-pointer): pressiona, arrasta por um
//! caminho e solta. É o que falta ao `wlrctl`, que só clica. Serve para escrever e desenhar
//! à mão, arrastar controles e mover coisas.
use anyhow::{Context, Result, ensure};
use std::time::{Duration, Instant};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_output, wl_pointer, wl_registry};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1, zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

const BOTAO_ESQUERDO: u32 = 0x110;

#[derive(Default)]
struct Estado {
    /// (saída, nome) à medida que o compositor informa.
    nomes: Vec<(wl_output::WlOutput, String)>,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Estado {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_output::WlOutput, ()> for Estado {
    fn event(e: &mut Self, saida: &wl_output::WlOutput, ev: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Name { name } = ev {
            e.nomes.push((saida.clone(), name));
        }
    }
}
impl Dispatch<ZwlrVirtualPointerManagerV1, ()> for Estado {
    fn event(_: &mut Self, _: &ZwlrVirtualPointerManagerV1, _: <ZwlrVirtualPointerManagerV1 as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ZwlrVirtualPointerV1, ()> for Estado {
    fn event(_: &mut Self, _: &ZwlrVirtualPointerV1, _: <ZwlrVirtualPointerV1 as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

/// Um caminho: pontos em pixels lógicos do monitor (os mesmos de `op clicar`), com fração.
pub type Caminho = Vec<(f64, f64)>;

/// Desenha cada caminho com o botão esquerdo apertado. `monitor` é o nome da saída e
/// (largura, altura) o tamanho lógico dela. `ms_por_ponto` dá o ritmo; `pausa` é chamado
/// entre os traços e pode interromper (freio).
pub fn tracar(monitor: &str, largura: i64, altura: i64, caminhos: &[Caminho], ms_por_ponto: f64, mut pausa: impl FnMut() -> Result<()>) -> Result<usize> {
    ensure!(largura > 0 && altura > 0, "monitor sem tamanho");
    let con = Connection::connect_to_env().context("não consegui conectar ao Wayland")?;
    let (globais, mut fila) = registry_queue_init::<Estado>(&con).context("o compositor não respondeu")?;
    let qh = fila.handle();
    let mut estado = Estado::default();
    let gerente: ZwlrVirtualPointerManagerV1 = globais.bind(&qh, 1..=2, ()).context("o compositor não oferece ponteiro virtual")?;
    let saidas: Vec<wl_output::WlOutput> = globais
        .contents()
        .clone_list()
        .into_iter()
        .filter(|g| g.interface == "wl_output")
        .map(|g| globais.registry().bind::<wl_output::WlOutput, _, _>(g.name, g.version.min(4), &qh, ()))
        .collect();
    fila.roundtrip(&mut estado)?;
    fila.roundtrip(&mut estado)?;
    let saida = estado.nomes.iter().find(|(_, n)| n == monitor).map(|(s, _)| s.clone()).or_else(|| (saidas.len() == 1).then(|| saidas[0].clone()));
    let saida = saida.with_context(|| format!("não achei a saída {monitor} no Wayland"))?;
    let p = gerente.create_virtual_pointer_with_output(None, Some(&saida), &qh, ());
    fila.roundtrip(&mut estado)?;
    // Frações de pixel: as coordenadas vão multiplicadas por 64.
    const F: f64 = 64.0;
    let (ex, ey) = ((largura as f64 * F) as u32, (altura as f64 * F) as u32);
    let inicio = Instant::now();
    let agora = || inicio.elapsed().as_millis() as u32;
    let mover = |x: f64, y: f64| {
        let (x, y) = (x.clamp(0.0, largura as f64 - 1.0), y.clamp(0.0, altura as f64 - 1.0));
        p.motion_absolute(agora(), (x * F) as u32, (y * F) as u32, ex, ey);
        p.frame();
    };
    let dormir = |ms: f64| std::thread::sleep(Duration::from_micros((ms * 1000.0) as u64));
    let mut feitos = 0;
    for caminho in caminhos.iter().filter(|c| !c.is_empty()) {
        pausa()?;
        let (x0, y0) = caminho[0];
        mover(x0, y0);
        con.flush()?;
        dormir(0.6);
        p.button(agora(), BOTAO_ESQUERDO, wl_pointer::ButtonState::Pressed);
        p.frame();
        con.flush()?;
        dormir(0.4);
        // Um ponto só é um toque: mexe um nada para o programa registrar o traço.
        if caminho.len() == 1 {
            mover(x0 + 0.5, y0);
        }
        for (x, y) in caminho.iter().skip(1) {
            mover(*x, *y);
            con.flush()?;
            dormir(ms_por_ponto);
        }
        p.button(agora(), BOTAO_ESQUERDO, wl_pointer::ButtonState::Released);
        p.frame();
        con.flush()?;
        dormir(0.6);
        feitos += 1;
    }
    fila.roundtrip(&mut estado)?;
    p.destroy();
    con.flush()?;
    Ok(feitos)
}
