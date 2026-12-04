# PulsoPC

Otimizador para Windows 10 e 11. Mostra o que está pesando no PC, explica cada ajuste antes de aplicar e deixa desfazer tudo. Gratuito, sem conta, sem telemetria e sem limites.

## O que ele faz

- **Dashboard:** CPU, memória, disco e rede em tempo real, com a nota do PC e o que mais vale fazer agora.
- **FPS Boost:** ajustes do Windows para mais quadros e menos travadas, com "Saiba mais" em cada um: por que funciona e exatamente o que muda no registro ou nos serviços.
- **Input Lag:** ajustes para reduzir o atraso entre o mouse e a tela.
- **Game Boost:** ao abrir um jogo, pausa o Windows Update e a indexação, usa um plano de energia rápido, aumenta a resolução do timer e rebaixa os programas em segundo plano. Você escolhe quais programas fecham sozinhos (Discord, OBS e Spotify nunca). Tudo volta quando o jogo fecha.
- **Apps:** lista os programas instalados e ajuda a remover os que não usa.
- **Memória:** libera a lista em espera do Windows só quando a memória livre está baixa, e avisa quando um processo cresce sem parar (possível vazamento).
- **Rede:** teste de ping, jitter e bufferbloat, sinal do Wi-Fi, apps com conexões abertas, troca de DNS e reset de rede.
- **BIOS:** temperaturas, saúde dos discos (SMART), desgaste da bateria e drivers de fabricante antigos.
- **Limpeza:** arquivos temporários, cache de navegadores, drivers antigos e Windows.old. Antes de apagar, mostra a lista; "Simular primeiro" não apaga nada.
- **Debloat:** remove apps que vêm de fábrica e não são usados, e corta propagandas e sugestões do Windows.
- **Atualizações:** instala Visual C++, DirectX e .NET que faltam para jogos, e o driver da placa de vídeo pela fonte oficial.
- **Processos:** lista o que está rodando, com prioridade e botão de encerrar (processos do sistema ficam protegidos).
- **Personalização e Configurações:** temas, tamanho do texto, exportar e importar a configuração, histórico e diagnóstico que fica só no PC.
- **Bandeja:** fechar a janela deixa o PulsoPC perto do relógio, com menu para Game Boost, perfil, liberar memória e limpar temporários.

## Segurança

- Antes da primeira mudança do dia, e sempre antes de "Otimizar tudo", o app cria um ponto de restauração do Windows.
- Cada ajuste guarda o valor anterior. "Desfazer tudo" no Histórico volta tudo.
- Ajustes de risco médio ou alto nunca são ligados sozinhos: pedem confirmação.
- Se o Windows cair duas vezes depois de um lote de ajustes, o lote é desfeito sozinho na abertura seguinte.
- Só usa APIs documentadas do Windows: sem injeção em processos, sem hooks e sem driver próprio, o que é importante para jogos com anticheat de kernel.

## Instalação automática (PowerShell)

Abra o PowerShell e cole o bloco abaixo. Ele baixa a versão mais nova da Release do GitHub, confere a assinatura do arquivo (SHA-256) e instala sem perguntas. O Windows vai pedir a permissão de administrador uma vez.

```powershell
$r = Invoke-RestMethod 'https://api.github.com/repos/rpg12e3-ctrl/pulsopc/releases/latest' -Headers @{ 'User-Agent' = 'PulsoPC' }
$a = $r.assets | Where-Object { $_.name -like '*Setup*.exe' } | Select-Object -First 1
$f = Join-Path $env:TEMP $a.name
Invoke-WebRequest $a.browser_download_url -OutFile $f
$h = (Get-FileHash $f -Algorithm SHA256).Hash
if ($a.digest -and "sha256:$h" -ne $a.digest) { throw 'O arquivo baixado não confere com o publicado. Nada foi instalado.' }
Start-Process $f -ArgumentList '--silent' -Verb RunAs -Wait
Write-Host 'PulsoPC instalado. Abra pelo menu Iniciar.'
```

Esse comando só funciona depois que a Release estiver publicada no GitHub. Para instalar manualmente, baixe o `PulsoPC-Setup-<versão>.exe` na página de Releases e execute.

## Requisitos

- Windows 10 ou 11, 64 bits.
- Administrador para os ajustes do sistema. O app pede isso uma vez, na primeira abertura.

## Compilar

Na pasta `app`, com o Rust instalado:

```powershell
cargo build --release
```

Para gerar o instalador e o pacote para distribuir:

```powershell
powershell -ExecutionPolicy Bypass -File tools\montar-versao.ps1 -Repo "usuario/pulsopc"
```

Sem `-Repo`, a versão não procura atualizações sozinha. Um certificado de assinatura é opcional (`-Pfx`); sem ele, o Windows mostra o aviso "O Windows protegeu o computador".

## Licença

Ainda não definida.
