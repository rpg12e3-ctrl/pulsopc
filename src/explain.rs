//! Explica em português simples por que algo falhou e o que fazer.
//! Os erros brutos (registro, serviços, PowerShell) chegam em português ou inglês, conforme o Windows.

/// (trechos que identificam o erro, explicação + o que fazer)
const RULES: &[(&[&str], &str)] = &[
    (
        &["acesso negado", "access is denied", "access denied", "0x80070005", "os error 5", "unauthorizedaccess", "permission"],
        "O Windows negou a permissão. Abra o PulsoPC como administrador; se já estiver, um antivírus ou uma política da empresa está bloqueando.",
    ),
    (
        &["tamper", "adulteração", "adulteracao"],
        "A Proteção contra adulteração do Microsoft Defender bloqueou. Desligue-a em Segurança do Windows > Proteção contra vírus e ameaças > Configurações, e tente de novo.",
    ),
    (
        &["política", "policy", "group policy", "gpo"],
        "Uma política do sistema (de empresa ou escola) controla esta opção. Só o administrador da rede pode liberar.",
    ),
    (
        &["não foi possível encontrar", "nao foi possivel encontrar", "não pode encontrar", "nao pode encontrar", "cannot find", "not found", "os error 2", "não existe", "does not exist", "0x80070002"],
        "Este item não existe nesta versão do Windows: o ajuste não se aplica a este PC.",
    ),
    (
        &["tempo limite", "timed out", "timeout", "demorou"],
        "O comando demorou demais para responder. Tente de novo; se repetir, reinicie o PC e tente outra vez.",
    ),
    (
        &["em uso", "being used", "os error 32", "sharing violation"],
        "Um programa está usando o arquivo. Feche os programas abertos (ou reinicie) e tente de novo.",
    ),
    (
        &["marked for deletion", "marcado para exclusão", "1072"],
        "O serviço está sendo removido pelo Windows. Reinicie o PC e tente de novo.",
    ),
    (
        &["dependent", "dependente", "1051"],
        "Outros serviços dependem deste. Desligá-lo agora poderia quebrar algo, então o Windows recusou.",
    ),
    (
        &["não salva", "nao salva", "não foi salva", "disco cheio", "no space", "os error 112"],
        "Não foi possível salvar a cópia para desfazer (disco cheio ou pasta protegida). Libere espaço e desfaça este ajuste antes de reiniciar.",
    ),
    (
        &["powershell", "não é reconhecido", "is not recognized"],
        "O PowerShell do Windows não respondeu como esperado. Ele pode estar desativado ou corrompido; rode \"sfc /scannow\" como administrador.",
    ),
];

/// Texto amigável para um erro bruto. Mantém o detalhe original no fim (curto) para diagnóstico.
pub fn failure(raw: &str) -> String {
    let low = raw.to_lowercase();
    let short: String = raw.trim().lines().last().unwrap_or("").chars().take(120).collect();
    for (keys, msg) in RULES {
        if keys.iter().any(|k| low.contains(k)) {
            return if short.is_empty() { (*msg).to_string() } else { format!("{} (detalhe: {})", msg, short) };
        }
    }
    if short.is_empty() {
        "Falhou sem mensagem do Windows. Tente de novo; se repetir, gere um ponto de restauração e reinicie.".into()
    } else {
        format!("Falhou: {}", short)
    }
}

/// "Por que funciona" dos ajustes que mais mexem no desempenho em jogos.
const WHY: &[(&str, &str)] = &[
    ("enable-game-mode", "O Modo de Jogo dá prioridade de CPU e GPU ao jogo em primeiro plano e segura o Windows Update e notificações enquanto ele roda."),
    ("enable-hags", "Com o agendamento de GPU por hardware, a própria placa de vídeo organiza a fila de quadros, tirando trabalho da CPU. Ajuda mais em CPUs fracas e é exigido pelo DLSS Frame Generation. Precisa de GPU e driver compatíveis (NVIDIA 10xx+, AMD RX 5000+)."),
    ("enable-windowed-game-optimizations", "Jogos DirectX 10/11 em janela ou tela cheia sem bordas passam a usar o modelo de apresentação flip, com latência parecida com a tela cheia exclusiva e suporte a VRR."),
    ("disable-game-dvr", "A gravação em segundo plano mantém um buffer de vídeo contínuo, que gasta codificador de vídeo, VRAM e disco o tempo todo."),
    ("disable-mouse-acceleration", "Sem a \"precisão aprimorada do ponteiro\", o cursor anda exatamente o que o mouse anda. A mira fica consistente, independente da velocidade do movimento."),
    ("disable-vbs", "A segurança baseada em virtualização (VBS/HVCI) roda parte do Windows num hipervisor. Em testes de jogos ela custa de 5% a 15% de FPS em vários títulos. Desligar reduz a proteção contra malware de kernel; alguns anticheats e o Windows 11 em empresas exigem VBS ligada."),
    ("disable-hvci", "A integridade de memória confere cada driver em tempo real dentro da VBS. Custa desempenho em CPUs sem MBEC (Intel antes da 7ª geração, AMD antes do Zen 2). Desligar reduz a proteção contra drivers maliciosos."),
    ("disable-power-throttling", "O Power Throttling põe programas em segundo plano em núcleos econômicos e frequência baixa. Desligado, nada é estrangulado: ajuda quando o jogo depende de processos auxiliares (launcher, anticheat, voz)."),
    ("disable-sysmain", "O SysMain (Superfetch) pré-carrega programas na RAM. Em SSD o ganho é mínimo e ele causa uso de disco em picos; em HD ele ajuda, por isso o app não o desliga em PCs com HD."),
    ("disable-wsearch", "A indexação de busca lê o disco em segundo plano para montar o índice. Desligar acaba com esse uso de disco, mas a busca do Menu Iniciar fica mais lenta."),
    ("disable-usb-selective-suspend", "O USB deixa de desligar portas ociosas para economizar energia. Evita atrasos e desconexões de mouse, teclado e headset sem fio."),
    ("disable-pcie-power-saving", "O ASPM coloca a placa de vídeo e o SSD NVMe em estados de baixa energia entre usos. Desligado, eles respondem sem o atraso de \"acordar\"."),
    ("pagefile-auto", "Com o arquivo de paginação gerenciado pelo Windows, ele cresce quando a RAM acaba, em vez de o jogo fechar com erro de memória. Tamanhos fixos pequenos são causa comum de travamentos em jogos pesados."),
    ("disable-mpo", "Os planos de sobreposição múltipla (MPO) causam piscadas e travadinhas em algumas combinações de driver e monitor. Desligar resolve esses casos; sem o problema, não muda nada."),
    ("gpu-msi-mode", "No modo MSI a placa de vídeo sinaliza interrupções por mensagem em vez de linha compartilhada, o que reduz a latência de interrupção."),
    ("disable-telemetry", "Reduz a coleta e o envio de dados de diagnóstico para a Microsoft: menos tarefas de fundo usando disco e rede."),
    ("disable-copilot", "O Copilot deixa de carregar com o Windows e o botão some da barra."),
    ("disable-recall", "O Recall tira capturas de tela periódicas e as analisa com IA no próprio PC, gastando disco, CPU e NPU."),
    ("disable-background-apps", "Apps da Store deixam de rodar em segundo plano quando fechados."),
    ("visual-effects-performance", "Desliga animações e sombras do Windows. Em PCs fracos a interface responde mais rápido; em PCs bons a diferença é pequena."),
    ("disable-onedrive", "O OneDrive para de sincronizar e de iniciar com o Windows. Os arquivos que já estão só na nuvem continuam lá, acessíveis pelo site."),
    ("disable-gamebar", "A sobreposição do Xbox Game Bar deixa de abrir. Jogos que dependem dela para conquistas, capturas ou chat do Xbox podem reclamar."),
];

fn reg_root(r: crate::tweaks::Root) -> &'static str {
    match r {
        crate::tweaks::Root::Cu => "HKCU",
        crate::tweaks::Root::Lm => "HKLM",
    }
}

/// Texto do "Saiba mais": por que funciona (quando conhecido) e exatamente o que muda no sistema.
pub fn learn_more(t: &crate::tweaks::Tweak) -> Vec<String> {
    use crate::tweaks::{Op, Val};
    let mut v = Vec::new();
    if let Some((_, w)) = WHY.iter().find(|(id, _)| *id == t.id) {
        v.push(format!("Por que: {}", w));
    }
    v.push("O que muda:".into());
    for op in t.ops {
        v.push(match op {
            Op::Reg(root, path, name, val) => {
                let val = match val {
                    Val::D(d) => d.to_string(),
                    Val::S(s) => format!("\"{}\"", s),
                    Val::B(b) => format!("{} bytes", b.len()),
                };
                format!("  • Registro {}\\{} → {} = {}", reg_root(*root), path, name, val)
            }
            Op::Svc(name, start) => format!(
                "  • Serviço {} → início {}",
                name,
                match start {
                    4 => "desativado",
                    3 => "manual",
                    2 => "automático",
                    _ => "outro",
                }
            ),
            Op::Cmd { .. } => "  • Comando do Windows (PowerShell); o valor de antes é guardado para desfazer".into(),
        });
    }
    v.push(match t.restart.label() {
        Some(r) => format!("Quando vale: {}.", r.to_lowercase()),
        None => "Quando vale: na hora.".into(),
    });
    v.push("Para desfazer: desligue o interruptor ou use o Histórico. O valor de antes fica guardado.".into());
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saiba_mais_cobre_ids_reais() {
        for (id, _) in WHY {
            assert!(crate::tweaks::find(id).is_some(), "id inexistente no WHY: {}", id);
        }
        let t = crate::tweaks::find("enable-hags").unwrap();
        let l = learn_more(t);
        assert!(l[0].starts_with("Por que"));
        assert!(l.iter().any(|x| x.contains("HwSchMode")));
    }

    #[test]
    fn explica_erros_comuns() {
        assert!(failure("Acesso negado. (os error 5)").starts_with("O Windows negou a permissão"));
        assert!(failure("Access is denied.").starts_with("O Windows negou a permissão"));
        assert!(failure("O sistema não pode encontrar o arquivo especificado. (os error 2)").contains("não se aplica"));
        assert!(failure("algo estranho").starts_with("Falhou: algo estranho"));
        assert!(failure("").starts_with("Falhou sem mensagem"));
    }
}
