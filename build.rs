//! Gera o ícone do app (quadrado azul arredondado com a linha de pulso) e embute no .exe
//! junto com as informações de versão e o manifesto do Windows.

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::{ExtendedColorType, Rgba, RgbaImage};
use std::path::PathBuf;

include!("icon_art.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=icon_art.rs");
    println!("cargo:rerun-if-changed=pulso-pc.manifest");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());

    // PNG para o ícone da janela
    draw_logo(256).save(out.join("icon.png")).expect("icon.png");

    // .ico com vários tamanhos para o Explorer e a barra de tarefas
    let mut frames = Vec::new();
    for size in [256u32, 128, 64, 48, 32, 24, 16] {
        let img = draw_logo(size);
        frames.push(IcoFrame::as_png(img.as_raw(), size, size, ExtendedColorType::Rgba8).expect("frame"));
    }
    let ico_path = out.join("app.ico");
    let f = std::fs::File::create(&ico_path).expect("app.ico");
    IcoEncoder::new(f).encode_images(&frames).expect("ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(ico_path.to_str().unwrap())
            .set("ProductName", "PulsoPC")
            .set("FileDescription", "PulsoPC - Otimizador para Windows")
            .set("CompanyName", "PulsoPC")
            .set("LegalCopyright", "PulsoPC - uso livre")
            .set("OriginalFilename", "PulsoPC.exe")
            .set("InternalName", "PulsoPC")
            .set_manifest_file(&manifest_with_version("pulso-pc.manifest"));
        if let Err(e) = res.compile() {
            println!("cargo:warning=recursos do Windows não embutidos: {}", e);
        }
    }
}

/// Copia o manifesto para OUT_DIR com a versão do Cargo.toml (assim o número nunca fica
/// para trás) e devolve o caminho da cópia. Vai como arquivo: embutido como texto no .rc,
/// cada linha ganha um espaço na frente e o `<?xml` deixa de ser válido.
fn manifest_with_version(path: &str) -> String {
    let text = std::fs::read_to_string(path).expect("manifesto");
    let ver = format!("{}.0", std::env::var("CARGO_PKG_VERSION").unwrap());
    // primeira <assemblyIdentity> (a do próprio programa, não a das dependências)
    let key = "version=\"";
    match text.find("<assemblyIdentity").and_then(|a| text[a..].find(key).map(|i| a + i)) {
        Some(i) => {
            let start = i + key.len();
            let end = start + text[start..].find('"').expect("versão no manifesto");
            let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.manifest");
            std::fs::write(&out, format!("{}{}{}", &text[..start], ver, &text[end..])).expect("manifesto");
            out.to_string_lossy().into_owned()
        }
        None => path.to_string(),
    }
}
