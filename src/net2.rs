//! Rede avançada: ping com jitter/perda, teste de bufferbloat, dados do Wi-Fi,
//! apps usando a rede, reset da pilha de rede e QoS (DSCP) por jogo.
//!
//! Tudo aqui usa só comandos e APIs documentados do Windows (PowerShell, netsh,
//! ipconfig, sockets TCP). Nada é injetado em processo nenhum: seguro com anticheat.
//! Funções que chamam programas externos ou fazem medições bloqueiam a thread.

use crate::sys;
use std::collections::HashMap;
use std::net::ToSocketAddrs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- ping

/// Resultado de uma série de "pings" (tempo de conexão TCP).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PingStats {
    /// Média das respostas, em ms.
    pub avg_ms: f32,
    pub min_ms: f32,
    pub max_ms: f32,
    /// Variação média entre respostas seguidas, em ms.
    pub jitter_ms: f32,
    /// Porcentagem de tentativas sem resposta (0–100).
    pub loss_pct: f32,
    /// Quantas tentativas foram feitas (com ou sem resposta).
    pub samples: u32,
}

/// Intervalo entre uma medição e a próxima.
const PING_GAP: Duration = Duration::from_millis(200);

/// Calcula as estatísticas a partir das medições (`None` = sem resposta).
/// Jitter = média da diferença absoluta entre respostas consecutivas.
fn stats(samples: &[Option<f32>]) -> PingStats {
    let total = samples.len();
    let ok: Vec<f32> = samples.iter().flatten().copied().filter(|v| v.is_finite()).collect();
    let loss_pct = if total == 0 {
        0.0
    } else {
        (total - ok.len()) as f32 * 100.0 / total as f32
    };
    if ok.is_empty() {
        return PingStats { loss_pct, samples: total as u32, ..Default::default() };
    }
    let avg_ms = ok.iter().sum::<f32>() / ok.len() as f32;
    let min_ms = ok.iter().copied().fold(f32::INFINITY, f32::min);
    let max_ms = ok.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let jitter_ms = if ok.len() < 2 {
        0.0
    } else {
        ok.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / (ok.len() - 1) as f32
    };
    PingStats { avg_ms, min_ms, max_ms, jitter_ms, loss_pct, samples: total as u32 }
}

/// Resolve `host` (nome ou IP) para um endereço "ip:443" aceito por `sys::tcp_ping`.
fn resolve_443(host: &str) -> Option<String> {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() {
        return None;
    }
    // IPv6 literal precisa de colchetes para virar "ip:porta".
    let target = if host.contains(':') { format!("[{}]:443", host) } else { format!("{}:443", host) };
    let mut addrs = target.to_socket_addrs().ok()?;
    addrs.next().map(|a| a.to_string())
}

/// Mede `count` vezes o tempo de conexão TCP até `host` na porta 443 (sem ICMP,
/// não precisa de administrador e passa por firewalls que bloqueiam ping).
/// Se o nome não resolver, todas as tentativas contam como perdidas.
///
/// Bloqueia: chame fora da thread da interface.
pub fn ping_test(host: &str, count: u32) -> PingStats {
    let addr = resolve_443(host);
    let mut samples = Vec::with_capacity(count as usize);
    for i in 0..count {
        samples.push(addr.as_deref().and_then(sys::tcp_ping));
        if i + 1 < count {
            thread::sleep(PING_GAP);
        }
    }
    stats(&samples)
}

// ---------------------------------------------------------------- bufferbloat

/// Alvo dos pings no teste de bufferbloat (Cloudflare, responde em 443 no mundo todo).
const BLOAT_PING_HOST: &str = "1.1.1.1";
/// Arquivo grande para saturar o download (100 MB, gerado na hora pela Cloudflare).
const BLOAT_URL: &str = "https://speed.cloudflare.com/__down?bytes=100000000";
/// Quanto tempo o download fica rodando.
const BLOAT_WINDOW_MS: u64 = 10_000;
/// Espera o PowerShell abrir e o download ganhar velocidade antes de medir.
const BLOAT_RAMP: Duration = Duration::from_millis(2_000);

/// Nota do bufferbloat a partir do aumento de latência com a linha carregada.
/// A < 5 ms, B < 30, C < 60, D < 200, F acima disso.
fn grade(increase_ms: f32) -> char {
    if !increase_ms.is_finite() {
        return 'F';
    }
    match increase_ms.max(0.0) {
        x if x < 5.0 => 'A',
        x if x < 30.0 => 'B',
        x if x < 60.0 => 'C',
        x if x < 200.0 => 'D',
        _ => 'F',
    }
}

/// Script que baixa por ~10 s e para sozinho; devolve os bytes recebidos.
/// TLS 1.2 forçado porque o PowerShell 5.1 do Windows 10 pode começar só com TLS 1.0.
fn bloat_script() -> String {
    format!(
        "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
         $sw = [Diagnostics.Stopwatch]::StartNew(); \
         $r = [Net.WebRequest]::Create('{url}'); $r.Timeout = 15000; $r.ReadWriteTimeout = 5000; \
         $resp = $r.GetResponse(); $s = $resp.GetResponseStream(); \
         $b = New-Object byte[] 262144; $t = [long]0; \
         while ($sw.ElapsedMilliseconds -lt {ms}) {{ $n = $s.Read($b, 0, $b.Length); if ($n -le 0) {{ break }}; $t += $n }}; \
         $s.Close(); $resp.Close(); $t",
        url = sys::ps_quote(BLOAT_URL),
        ms = BLOAT_WINDOW_MS
    )
}

/// Teste de bufferbloat: mede a latência com a rede parada, depois de novo enquanto
/// um download grande ocupa a banda. Devolve (ocioso, carregado, nota A..F).
/// Gasta até ~100 MB de franquia (o download é cortado após ~10 s).
///
/// Bloqueia: chame fora da thread da interface (leva ~15 s).
pub fn bufferbloat_test() -> Result<(PingStats, PingStats, char), String> {
    let addr = resolve_443(BLOAT_PING_HOST).ok_or("não foi possível resolver o servidor de teste")?;
    let idle = ping_test(&addr_host(&addr), 10);
    if idle.loss_pct >= 100.0 {
        return Err("sem resposta do servidor de teste; verifique a conexão".into());
    }

    let done = Arc::new(AtomicBool::new(false));
    let flag = done.clone();
    let script = bloat_script();
    let dl = thread::spawn(move || {
        let limit = Duration::from_millis(BLOAT_WINDOW_MS) + Duration::from_secs(20);
        let r = sys::ps_timeout(&script, limit);
        flag.store(true, Ordering::SeqCst);
        r
    });

    thread::sleep(BLOAT_RAMP);
    let started = Instant::now();
    let mut samples = Vec::new();
    while !done.load(Ordering::SeqCst) && started.elapsed() < Duration::from_millis(BLOAT_WINDOW_MS) {
        samples.push(sys::tcp_ping(&addr));
        thread::sleep(PING_GAP);
    }
    let result = dl.join().map_err(|_| "o download de teste falhou".to_string())?;
    let bytes: u64 = match result {
        Ok(out) => out.trim().lines().last().and_then(|l| l.trim().parse().ok()).unwrap_or(0),
        Err(e) => return Err(format!("o download de teste falhou: {}", e)),
    };
    if bytes == 0 || samples.is_empty() {
        return Err("o download de teste não começou; tente de novo".into());
    }
    let loaded = stats(&samples);
    let g = if loaded.loss_pct >= 100.0 { 'F' } else { grade(loaded.avg_ms - idle.avg_ms) };
    Ok((idle, loaded, g))
}

/// Tira a porta de um "ip:443" / "[ipv6]:443" devolvido por `resolve_443`.
fn addr_host(addr: &str) -> String {
    match addr.rsplit_once(':') {
        Some((h, _)) => h.trim_start_matches('[').trim_end_matches(']').to_string(),
        None => addr.to_string(),
    }
}

// ---------------------------------------------------------------- Wi-Fi

/// Dados da conexão Wi-Fi atual.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WifiInfo {
    pub ssid: String,
    /// Qualidade do sinal informada pelo Windows (0–100).
    pub signal_pct: u8,
    /// Faixa, ex. "5 GHz" (vazio se o Windows não informar e o canal não permitir deduzir).
    pub band: String,
    pub channel: Option<u32>,
    pub rx_mbps: Option<f32>,
    pub tx_mbps: Option<f32>,
}

/// Lê a saída de `netsh wlan show interfaces` sem depender do idioma do Windows:
/// - SSID: chave exatamente "SSID" (não é traduzida);
/// - sinal: valor terminado em '%';
/// - faixa: valor terminado em "GHz";
/// - canal: primeiro valor só numérico entre a linha do SSID e as taxas;
/// - taxas: linhas com "(Mbps)" — a primeira é recepção, a segunda é transmissão.
///
/// Com mais de uma placa, usa a primeira que tem SSID (conectada).
fn parse_wlan(text: &str) -> Option<WifiInfo> {
    let mut best: Option<WifiInfo> = None;
    let mut cur: Option<WifiInfo> = None;
    let mut rates = 0u8;
    let mut after_ssid = false;

    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        let key = k.trim();
        let val = v.trim();
        if key == "SSID" {
            if let Some(done) = cur.take() {
                best.get_or_insert(done);
            }
            if val.is_empty() {
                continue;
            }
            cur = Some(WifiInfo { ssid: val.to_string(), ..Default::default() });
            rates = 0;
            after_ssid = true;
            continue;
        }
        let Some(info) = cur.as_mut() else { continue };
        if key.contains("(Mbps)") {
            let n = val.replace(',', ".").parse::<f32>().ok();
            match rates {
                0 => info.rx_mbps = n,
                1 => info.tx_mbps = n,
                _ => {}
            }
            rates = rates.saturating_add(1);
            after_ssid = false;
        } else if let Some(p) = val.strip_suffix('%') {
            if let Ok(n) = p.trim().parse::<u32>() {
                info.signal_pct = n.min(100) as u8;
            }
        } else if val.ends_with("GHz") {
            info.band = val.to_string();
        } else if after_ssid && info.channel.is_none() && !val.is_empty() && val.chars().all(|c| c.is_ascii_digit()) {
            info.channel = val.parse().ok();
        }
    }
    if let Some(done) = cur {
        best.get_or_insert(done);
    }
    let mut info = best?;
    if info.band.is_empty() {
        // Windows 10 antigo não mostra a faixa: deduz pelo canal (6 GHz não dá para separar).
        info.band = match info.channel {
            Some(1..=14) => "2,4 GHz".into(),
            Some(_) => "5 GHz".into(),
            None => String::new(),
        };
    }
    Some(info)
}

/// Wi-Fi conectado agora (`None` se não houver placa Wi-Fi ou ela estiver desconectada).
///
/// Bloqueia: chame fora da thread da interface.
pub fn wifi() -> Option<WifiInfo> {
    let out = sys::run_timeout("netsh.exe", &["wlan", "show", "interfaces"], Duration::from_secs(10)).ok()?;
    parse_wlan(&out)
}

// ---------------------------------------------------------------- apps na rede

/// Lê linhas "nome<TAB>conexões", soma por executável e ordena (mais conexões primeiro).
fn parse_conn_counts(text: &str) -> Vec<(String, u32)> {
    let mut map: HashMap<String, u32> = HashMap::new();
    for line in text.lines() {
        let Some((name, n)) = line.trim().split_once('\t') else { continue };
        let name = name.trim();
        let Ok(n) = n.trim().parse::<u32>() else { continue };
        if name.is_empty() || n == 0 {
            continue;
        }
        *map.entry(name.to_string()).or_insert(0) += n;
    }
    let mut v: Vec<(String, u32)> = map.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    v
}

/// Programas com conexões TCP estabelecidas agora, com a quantidade de conexões de
/// cada um (processos com o mesmo executável são somados). Ordenado do maior para o menor.
///
/// Só conta conexões: bytes enviados/recebidos por processo não estão disponíveis sem
/// rastreamento ETW (como o Monitor de Recursos faz), que este módulo não usa.
/// Se o processo já tiver fechado, o nome vem como "pid N".
///
/// Bloqueia: chame fora da thread da interface.
pub fn apps_on_network() -> Vec<(String, u32)> {
    let script = "Get-NetTCPConnection -State Established -ErrorAction SilentlyContinue | \
        Where-Object { $_.OwningProcess -ne 0 } | Group-Object OwningProcess | ForEach-Object { \
        $p = Get-Process -Id ([int]$_.Name) -ErrorAction SilentlyContinue; \
        $n = if ($p) { $p.ProcessName + '.exe' } else { 'pid ' + $_.Name }; \
        \"$n`t$($_.Count)\" }";
    match sys::ps_timeout(script, Duration::from_secs(30)) {
        Ok(out) => parse_conn_counts(&out),
        Err(_) => Vec::new(),
    }
}

// ---------------------------------------------------------------- reset de rede

/// Reseta a pilha de rede: limpa o cache DNS (`ipconfig /flushdns`), refaz o catálogo
/// Winsock (`netsh winsock reset`) e as configurações TCP/IP (`netsh int ip reset`).
/// IPs fixos e DNS manuais das placas voltam para automático. Precisa reiniciar o PC.
///
/// Requer administrador. Bloqueia: chame fora da thread da interface.
pub fn reset_network() -> Result<String, String> {
    if !sys::is_admin() {
        return Err("O reset de rede precisa do PulsoPC aberto como administrador.".into());
    }
    let limit = Duration::from_secs(60);
    let steps: [(&str, &str, &[&str]); 3] = [
        ("cache DNS", "ipconfig.exe", &["/flushdns"]),
        ("Winsock", "netsh.exe", &["winsock", "reset"]),
        ("TCP/IP", "netsh.exe", &["int", "ip", "reset"]),
    ];
    let mut failed = Vec::new();
    for (label, exe, args) in steps {
        if let Err(e) = sys::run_timeout(exe, args, limit) {
            failed.push(format!("{} ({})", label, sys::error_summary(&e, "")));
        }
    }
    if failed.len() == steps.len() {
        return Err(format!("Nenhuma etapa do reset funcionou: {}", failed.join("; ")));
    }
    let mut msg = String::from("Rede resetada. Reinicie o computador para concluir.");
    if !failed.is_empty() {
        msg.push_str(&format!(" Etapas com aviso: {}.", failed.join("; ")));
    }
    Ok(msg)
}

// ---------------------------------------------------------------- QoS por jogo

/// Aceita só nomes de executável simples (sem caminho): letras, números, `.`, `_`, `-`
/// e espaço, terminando em ".exe".
fn valid_exe_name(exe: &str) -> bool {
    let n = exe.trim();
    n.len() > 4
        && n.len() <= 260
        && n.to_ascii_lowercase().ends_with(".exe")
        && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' '))
}

/// Liga/desliga uma política de QoS que marca o tráfego do jogo com DSCP 46
/// (Expedited Forwarding) em todos os perfis de rede. Política: "PulsoPC <exe>".
///
/// Aviso: opcional e de efeito limitado. A marcação só ajuda se o roteador/rede
/// respeitarem DSCP (a maioria dos roteadores domésticos e provedores ignora); fora de
/// domínio, o Windows também pode deixar de aplicar a marcação. Não acelera a internet.
///
/// Requer administrador. Bloqueia: chame fora da thread da interface.
pub fn qos_for_game(exe_name: &str, enable: bool) -> Result<(), String> {
    let exe = exe_name.trim();
    if !valid_exe_name(exe) {
        return Err("Nome de executável inválido (use só o nome, ex.: jogo.exe).".into());
    }
    let name = sys::ps_quote(&format!("PulsoPC {}", exe));
    let remove = format!(
        "Get-NetQosPolicy -Name '{n}' -ErrorAction SilentlyContinue | Remove-NetQosPolicy -Confirm:$false -ErrorAction Stop",
        n = name
    );
    let script = if enable {
        format!(
            "{remove}; New-NetQosPolicy -Name '{n}' -AppPathNameMatchCondition '{exe}' -DSCPAction 46 -NetworkProfile All -ErrorAction Stop | Out-Null",
            remove = remove,
            n = name,
            exe = sys::ps_quote(exe)
        )
    } else {
        remove
    };
    sys::ps_timeout(&script, Duration::from_secs(30)).map(|_| ())
}

// ---------------------------------------------------------------- testes

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn stats_basic() {
        let s = stats(&[Some(10.0), Some(20.0), None, Some(16.0)]);
        assert_eq!(s.samples, 4);
        assert!(close(s.loss_pct, 25.0));
        assert!(close(s.avg_ms, 46.0 / 3.0));
        assert!(close(s.min_ms, 10.0));
        assert!(close(s.max_ms, 20.0));
        // |20-10| + |16-20| = 14, em 2 pares.
        assert!(close(s.jitter_ms, 7.0));
    }

    #[test]
    fn stats_empty_and_all_lost() {
        assert_eq!(stats(&[]), PingStats::default());
        let s = stats(&[None, None]);
        assert!(close(s.loss_pct, 100.0));
        assert_eq!(s.samples, 2);
        assert!(close(s.avg_ms, 0.0));
    }

    #[test]
    fn stats_single() {
        let s = stats(&[Some(12.5)]);
        assert!(close(s.jitter_ms, 0.0));
        assert!(close(s.avg_ms, 12.5));
        assert!(close(s.loss_pct, 0.0));
    }

    #[test]
    fn grade_thresholds() {
        assert_eq!(grade(-3.0), 'A');
        assert_eq!(grade(4.9), 'A');
        assert_eq!(grade(5.0), 'B');
        assert_eq!(grade(29.9), 'B');
        assert_eq!(grade(30.0), 'C');
        assert_eq!(grade(59.0), 'C');
        assert_eq!(grade(60.0), 'D');
        assert_eq!(grade(199.0), 'D');
        assert_eq!(grade(200.0), 'F');
        assert_eq!(grade(f32::NAN), 'F');
    }

    const WLAN_EN: &str = "
There is 1 interface on the system:

    Name                   : Wi-Fi
    Description            : Intel(R) Wi-Fi 6 AX201 160MHz
    GUID                   : 0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0
    Physical address       : aa:bb:cc:dd:ee:ff
    Interface type         : Primary
    State                  : connected
    SSID                   : Casa: 5G
    AP BSSID               : 11:22:33:44:55:66
    Band                   : 5 GHz
    Channel                : 36
    Connected Akm-cipher   : [ akm = 00-0f-ac:02, cipher = 00-0f-ac:04 ]
    Network type           : Infrastructure
    Radio type             : 802.11ax
    Authentication         : WPA2-Personal
    Cipher                 : CCMP
    Connection mode        : Auto Connect
    Receive rate (Mbps)    : 1201
    Transmit rate (Mbps)   : 960.5
    Signal                 : 92%
    Rssi                   : -45
    Profile                : Casa: 5G

    Hosted network status  : Not available
";

    const WLAN_PT: &str = "
Há 1 interface no sistema:

    Nome                   : Wi-Fi
    Descrição              : Realtek RTL8821CE 802.11ac PCIe Adapter
    GUID                   : 0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0
    Endereço físico        : aa:bb:cc:dd:ee:ff
    Estado                 : conectado
    SSID                   : MinhaRede
    BSSID                  : 11:22:33:44:55:66
    Tipo de rede           : Infraestrutura
    Tipo de rádio          : 802.11n
    Autenticação           : WPA2-Personal
    Codificação            : CCMP
    Modo de conexão        : Conexão automática
    Canal                  : 6
    Taxa de recepção (Mbps)  : 144,4
    Taxa de transmissão (Mbps) : 72
    Sinal                  : 70%
    Perfil                 : MinhaRede

    Status de rede hospedada  : Não disponível
";

    #[test]
    fn wlan_english() {
        let w = parse_wlan(WLAN_EN).expect("amostra em inglês");
        assert_eq!(w.ssid, "Casa: 5G");
        assert_eq!(w.signal_pct, 92);
        assert_eq!(w.band, "5 GHz");
        assert_eq!(w.channel, Some(36));
        assert_eq!(w.rx_mbps, Some(1201.0));
        assert_eq!(w.tx_mbps, Some(960.5));
    }

    #[test]
    fn wlan_portuguese() {
        let w = parse_wlan(WLAN_PT).expect("amostra em português");
        assert_eq!(w.ssid, "MinhaRede");
        assert_eq!(w.signal_pct, 70);
        assert_eq!(w.channel, Some(6));
        assert_eq!(w.band, "2,4 GHz");
        assert_eq!(w.rx_mbps, Some(144.4));
        assert_eq!(w.tx_mbps, Some(72.0));
    }

    #[test]
    fn wlan_disconnected() {
        let text = "
    Name                   : Wi-Fi
    State                  : disconnected
    Radio status           : Hardware On
";
        assert_eq!(parse_wlan(text), None);
        assert_eq!(parse_wlan(""), None);
    }

    #[test]
    fn conn_counts_merge_and_sort() {
        let out = "chrome.exe\t5\r\nsvchost.exe\t2\nchrome.exe\t4\nlixo\nsteam.exe\tx\nDiscord.exe\t2\n";
        let v = parse_conn_counts(out);
        assert_eq!(
            v,
            vec![
                ("chrome.exe".to_string(), 9),
                ("Discord.exe".to_string(), 2),
                ("svchost.exe".to_string(), 2),
            ]
        );
    }

    #[test]
    fn exe_validation() {
        assert!(valid_exe_name("cs2.exe"));
        assert!(valid_exe_name("Rocket League.EXE"));
        assert!(valid_exe_name("r5apex_dx12.exe"));
        assert!(!valid_exe_name(".exe"));
        assert!(!valid_exe_name("jogo"));
        assert!(!valid_exe_name("C:\\jogos\\x.exe"));
        assert!(!valid_exe_name("a'; Remove-Item x; '.exe"));
        assert!(!valid_exe_name("a$(calc).exe"));
    }

    #[test]
    fn addr_host_strips_port() {
        assert_eq!(addr_host("1.1.1.1:443"), "1.1.1.1");
        assert_eq!(addr_host("[2606:4700::1111]:443"), "2606:4700::1111");
    }
}
