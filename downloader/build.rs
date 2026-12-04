//! Ícone, versão e manifesto do baixador. Exige o repositório das versões (`PULSOPC_UPDATE_REPO`),
//! porque sem ele o baixador não teria de onde buscar o instalador.

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::{ExtendedColorType, Rgba, RgbaImage};
use std::path::PathBuf;

include!("../icon_art.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../icon_art.rs");
    println!("cargo:rerun-if-changed=downloader.manifest");
    println!("cargo:rerun-if-env-changed=PULSOPC_UPDATE_REPO");
    let repo = std::env::var("PULSOPC_UPDATE_REPO").unwrap_or_default();
    let repo = repo.trim();
    let ok = repo.matches('/').count() == 1
        && !repo.starts_with('/')
        && !repo.ends_with('/')
        && !repo.contains("..")
        && repo.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c));
    if !ok {
        panic!("O baixador precisa do repositório das versões: defina PULSOPC_UPDATE_REPO=usuario/repositorio (o montar-versao.ps1 faz isso com -Repo).");
    }
    println!("cargo:rustc-env=PULSOPC_REPO={}", repo);

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    draw_logo(256).save(out.join("icon.png")).expect("icon.png");
    let mut frames = Vec::new();
    for size in [256u32, 128, 64, 48, 32, 24, 16] {
        let img = draw_logo(size);
        frames.push(IcoFrame::as_png(img.as_raw(), size, size, ExtendedColorType::Rgba8).expect("frame"));
    }
    let ico = out.join("baixador.ico");
    IcoEncoder::new(std::fs::File::create(&ico).unwrap()).encode_images(&frames).expect("ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico.to_str().unwrap())
        .set("ProductName", "PulsoPC")
        .set("FileDescription", "Baixador do PulsoPC")
        .set("CompanyName", "PulsoPC")
        .set("LegalCopyright", "PulsoPC - uso livre")
        .set("OriginalFilename", "Baixar-PulsoPC.exe")
        .set_manifest_file(&manifest_with_version("downloader.manifest"));
    if let Err(e) = res.compile() {
        println!("cargo:warning=recursos do Windows não embutidos: {}", e);
    }
}

/// Copia o manifesto para OUT_DIR com a versão do Cargo.toml (vai como arquivo: embutido como
/// texto no .rc, cada linha ganha um espaço na frente e o `<?xml` deixa de ser válido).
fn manifest_with_version(path: &str) -> String {
    let text = std::fs::read_to_string(path).expect("manifesto");
    let ver = format!("{}.0", std::env::var("CARGO_PKG_VERSION").unwrap());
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
