//! Atualizações automáticas pelo GitHub Releases: confere a versão mais nova uma vez por dia,
//! baixa o instalador e o roda em modo silencioso (ele fecha o app, instala e reabre).
//!
//! Segurança: o instalador baixado roda com o mesmo nível do app (muitas vezes administrador).
//! Por isso o repositório é fixo no build (não pode ser trocado por um arquivo de configuração),
//! o link precisa ser do próprio repositório no GitHub e o arquivo só roda se o SHA-256 bater
//! com o que o GitHub publica para aquele arquivo da versão.

use crate::sys;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub setup_url: String,
    /// SHA-256 do instalador, em hexadecimal minúsculo (vem do campo `digest` do GitHub).
    pub sha256: String,
}

/// Repositório das versões: só o embutido no build (`PULSOPC_UPDATE_REPO`).
pub fn repo() -> Option<String> {
    option_env!("PULSOPC_UPDATE_REPO").map(|s| s.trim().to_string()).filter(|r| valid_repo(r))
}

fn valid_repo(r: &str) -> bool {
    r.matches('/').count() == 1 && !r.starts_with('/') && !r.ends_with('/') && !r.contains("..") && r.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))
}

fn parse(v: &str) -> Vec<u32> {
    v.trim().trim_start_matches(['v', 'V']).split('.').map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)).collect()
}

/// `a` é mais nova que `b`?
pub fn newer(a: &str, b: &str) -> bool {
    let (x, y) = (parse(a), parse(b));
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        if p != q {
            return p > q;
        }
    }
    false
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Pergunta ao GitHub qual é a última versão publicada.
pub fn check(repo: &str) -> Result<Option<Release>, String> {
    if !valid_repo(repo) {
        return Err("Nome de repositório inválido (use usuario/repositorio).".into());
    }
    let out = sys::ps(&format!(
        "$r = Invoke-RestMethod -Uri 'https://api.github.com/repos/{}/releases/latest' -Headers @{{ 'User-Agent' = 'PulsoPC' }} -TimeoutSec 20; \
         $a = $r.assets | Where-Object {{ $_.name -like '*Setup*.exe' }} | Select-Object -First 1; \
         \"$($r.tag_name)|$($a.browser_download_url)|$($r.html_url)|$($a.digest)\"",
        repo
    ))
    .map_err(|e| format!("Não foi possível consultar as versões: {}", e))?;
    let parts: Vec<&str> = out.trim().split('|').collect();
    if parts.len() < 4 || parts[0].is_empty() {
        return Ok(None);
    }
    let version: String = parts[0].trim_start_matches(['v', 'V']).chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    if version.is_empty() {
        return Ok(None);
    }
    let sha256 = parts[3].trim().strip_prefix("sha256:").unwrap_or("").to_ascii_lowercase();
    let rel = Release { version, setup_url: parts[1].trim().to_string(), sha256 };
    Ok(if newer(&rel.version, VERSION) { Some(rel) } else { None })
}

/// Baixa o instalador novo, confere o SHA-256 e o executa em modo de atualização.
/// Devolve quando ele já começou.
pub fn download_and_run(rel: &Release) -> Result<(), String> {
    use std::os::windows::fs::OpenOptionsExt;

    let Some(repo) = repo() else {
        return Err("Este build não tem endereço de atualizações.".into());
    };
    let prefix = format!("https://github.com/{}/releases/download/", repo);
    if !rel.setup_url.starts_with(&prefix) || rel.setup_url.contains('\'') {
        return Err("O link do instalador não é do repositório oficial; atualização cancelada.".into());
    }
    if !is_sha256_hex(&rel.sha256) {
        return Err("A versão publicada não informa o SHA-256 do instalador; atualização cancelada. Baixe pela página de versões.".into());
    }
    let dest = std::env::temp_dir().join(format!("PulsoPC-Setup-{}.exe", rel.version));
    let _ = std::fs::remove_file(&dest);
    sys::ps(&format!(
        "Invoke-WebRequest -Uri '{}' -OutFile '{}' -UseBasicParsing -TimeoutSec 300",
        rel.setup_url,
        dest.display().to_string().replace('\'', "''")
    ))
    .map_err(|e| format!("Falha ao baixar: {}", e))?;

    // Segura o arquivo aberto sem permitir escrita nem troca por outro programa
    // entre a conferência do hash e o início da instalação.
    const FILE_SHARE_READ: u32 = 0x1;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&dest)
        .map_err(|e| format!("Não foi possível abrir o instalador baixado: {}", e))?;
    let got = sys::ps(&format!("(Get-FileHash -Algorithm SHA256 -LiteralPath '{}').Hash", dest.display().to_string().replace('\'', "''")))
        .map_err(|e| format!("Não foi possível conferir o instalador: {}", e))?
        .trim()
        .to_ascii_lowercase();
    if got != rel.sha256 {
        drop(lock);
        let _ = std::fs::remove_file(&dest);
        return Err("O instalador baixado não confere com o publicado (SHA-256 diferente); ele foi apagado e nada foi instalado.".into());
    }
    // O instalador exige administrador (instala em Arquivos de Programas).
    let started = if sys::is_admin() {
        std::process::Command::new(&dest).arg("--update").spawn().map(|_| ()).map_err(|e| e.to_string())
    } else {
        sys::run_elevated(&dest, "--update")
    };
    drop(lock);
    started?;
    Ok(())
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repositorio_valido() {
        assert!(valid_repo("usuario/pulsopc"));
        assert!(!valid_repo("usuario/../x"));
        assert!(!valid_repo("a/b/c"));
        assert!(!valid_repo("usuario/repo'; calc"));
    }

    #[test]
    fn hash_sha256() {
        assert!(is_sha256_hex(&"a".repeat(64)));
        assert!(!is_sha256_hex("abc"));
    }
}
