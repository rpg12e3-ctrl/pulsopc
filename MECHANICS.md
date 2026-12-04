# PulsoPC — regras e números

Ficha das regras usadas por este app, tiradas do estudo do otimizador original
(um app Tauri: Rust + interface React embutida, compactada com brotli dentro do .exe).
Nenhum código do original foi copiado; tudo aqui foi escrito do zero a partir destas notas.

Fontes: endereços do `.exe` original (lidos com o motor de análise) ou da interface
embutida (arquivos `/assets/*.js` descompactados para leitura). Valores marcados
**estimado** foram procurados e não encontrados como número fixo.

## Páginas (ordem do menu)
Fonte: tabela de navegação no bundle `index-*.js` (`gD`) e traduções pt-BR (`nav`).

| Grupo | Páginas |
|---|---|
| — | Dashboard |
| Otimização | FPS Boost, Input Lag, Game Boost, Apps, Memória, Rede, BIOS |
| Sistema | Limpeza, Debloat, Atualizações, Processos, Personalização |
| Rodapé | Configurações |

O original marca Input Lag, Game Boost, Atualizações e Personalização como pagas
(`paidFeatures`) e verifica licença (`verify_license`, `license-required`).
**Aqui tudo é liberado: não existe licença, conta nem plano.**

## Nota de desempenho
- Faixas (fonte: `scoreBands-*.js`, função `u`): **≥ 92 excelente**, **≥ 80 bom**, **≥ 55 atenção**, abaixo disso **crítico**.
- Cores: ≥ 80 verde (success), ≥ 55 amarelo (warning), resto vermelho (danger) (mesma função, `r`).
- Cada ajuste tem um peso (`o.weight += r.weight` em `DashboardPage-*.js`); os números de peso vêm do backend e não foram lidos → **estimado**: seguro = 3, risco médio = 2, risco alto = 1.
- Fórmula final → **estimado**: `nota = 75 × (peso aplicado ÷ peso total dos ajustes de desempenho compatíveis) + 25 × saúde`, onde
  saúde = média de (RAM: 100 − 2,5 × (uso% − 60) quando acima de 60%), (disco livre: livre% × 5, até 100), (inicialização: 100 − 8 × (programas − 5)).
- Radar "Perfil da pontuação": porcentagem de peso aplicado por categoria.

## Ajustes (FPS Boost)
- O original tem 159 ajustes em 12 categorias (fonte: traduções `tweaks.items` / `tweaks.category`):
  Privacidade e Telemetria, Jogos, CPU e Kernel, GPU, Desempenho e Interface, Rede,
  Armazenamento / SSD, Serviços, Mouse e Teclado, Explorer e Barra de Tarefas, Debloat, Energia.
- Este app traz 158 deles com ações reais (registro, início de serviço, tarefas agendadas ou comandos), mais 4 próprios. Só falta `gpu-interrupt-affinity` (script complexo do original, risco de travar a GPU).
- Modelo de cada ajuste (fonte: scripts PowerShell embutidos em 0x140ee... e tabela em 0x140edd58a):
  1. **ler** o estado atual, 2. **guardar** o valor anterior, 3. **aplicar**, 4. **desfazer** devolvendo o valor guardado (`{value}`).
- Valores conhecidos lidos das strings do .exe:
  - Tarefa multimídia "Games": `GPU Priority = 8`, `Priority = 6`, `Scheduling Category = High`, `SFIO Priority = High` (string table, `SOFTWARE\...\SystemProfile\Tasks\Games`).
  - `SystemResponsiveness` (mesma tabela) → valor 10 **estimado**.
  - Tick dinâmico: `bcdedit /set disabledynamictick yes`; HPET: `bcdedit /deletevalue useplatformclock` (strings em 0x140ec…).
  - GPU MSI: `MSISupported = 1` em `…\Interrupt Management\MessageSignaledInterruptProperties` da GPU PCI com mais VRAM.
  - TDR: valor `TdrDelay` (string table) → 10 s **estimado**.
- Ajustes de risco médio/alto nunca entram na Otimização Rápida (fonte: motivo `skip.risk` "risco médio/alto").

## Otimização Rápida
Fonte: traduções `quick.stage` e motivos `quick.skip`; evento `quick-optimize://progress`.
Etapas: Analisando sistema → Verificando configurações → Identificando melhorias →
Preparando alterações → Aplicando otimizações → Limpando arquivos temporários →
Liberando memória → Validando resultado.
- Pula: risco médio/alto, aparência (cosmético), preferência pessoal, armazenamento em HD (não SSD), pouca RAM.
- Cria ponto de restauração antes (fonte: comando `create_restore_point`; chave `SystemRestorePointCreationFrequency`).
- Plano de energia: Alto desempenho (GUID `8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c`, 0x140b0de99).
- Só libera memória se o uso de RAM ≥ 60% → **estimado** (o original mostra "RAM em X% de uso, sem pressão para liberar"; o número não foi achado).
- Regras de exclusão — função **0x14021cf57** (decompilada; Ghidra estourou o tempo, lida com o decompilador embutido, 4478 linhas):
  - **"low-ram"**: `RAM total >> 33 == 0`, ou seja **menos de 8 GiB** (antes eu tinha estimado 16 GB; corrigido).
  - **"hdd"**: algum disco da lista tem a marca de disco de rotação (campo +0x5c == 1).
  - Também calcula "battery", "no-gpu" e "hags-unknown" (não implementados aqui: o app não lê bateria).
  - Qual ajuste cai em qual regra vem da tabela de ids em 0x140ec4aa8, onde os ids aparecem logo antes dos nomes das regras:
    hdd → `disable-prefetch`, `disable-sysmain`, `disable-ntfs-lastaccess`; low-ram → `disable-paging-executive` (**inferido** pela ordem da tabela).
  - O original também compara o plano pago do usuário (`sub_14019ca4e`) e pula ajustes "do Pro"; aqui não existe plano, então nada é pulado por isso.

## Liberar memória
Funções decompiladas com o Ghidra:
- **0x1402358a0** (orquestra): registra "memory release stage started / workingSet", mede, enxuga, mede de novo;
  depois "cachePurge"; se o purge der certo, **espera 300 ms** (`FUN_140912a50(0, 300000000)`) e mede de novo.
  Memória liberada = usada antes − usada depois (nunca negativa).
- **0x14026acba** (medir): memória usada = `total − disponível`.
- **0x14026ae58** (enxugar): para cada processo, `OpenProcess(0x500)` (SET_QUOTA | QUERY_INFORMATION) e `EmptyWorkingSet`.
- **0x14026af9a** (cachePurge): roda um script elevado que liga `SeProfileSingleProcessPrivilege` e `SeIncreaseQuotaPrivilege`
  e executa os comandos **`100, 3, 5, 4`** nessa ordem (dados em 0x140a8f080):
  `100` = `SetSystemFileCacheSize(-1, -1, 0)` (esvazia o cache de arquivos), `3` = lista modificada,
  `5` = lista em espera de baixa prioridade, `4` = lista em espera — via `NtSetSystemInformation(0x50, cmd, 4)`; para no primeiro erro.
  O original espera o resultado por até **10 s**, conferindo a cada **100 ms**. Aqui o app chama as mesmas funções direto (sem script), quando está como administrador.
- Liberação automática: limite padrão 85%, no máximo a cada 5 min → **estimado**.

## Rede
- 21 provedores DNS com endereços primário/secundário (fonte: tabela em 0x140ee0980; o original tem 23 nomes, todos com IP estão aqui).
- Benchmark: o original mede "resposta + rota"; aqui mede o tempo de uma consulta DNS real (melhor de 3) → método **estimado**.
- Limpar cache de rede = esvaziar cache DNS e tabela ARP (fonte: traduções `network.clean`).
- Restaurar DNS automático (DHCP) (fonte: comando `restore_dns_auto`).

## Limpeza
Abas (fonte: `cleanup.tab`): sistema, componentes (WinSxS), pastas vazias, drivers, espaço em disco, dispositivos fantasma.
Este app traz todas menos "drivers antigos".
Inclui o cache de Otimização de Entrega (`SoftwareDistribution\DeliveryOptimization`, string em 0x140af3048).

## Debloat
Lista de apps pré-instalados com nome do pacote (fonte: tabela em 0x140af36b8).

## Game Boost
- Preferência de GPU por jogo: `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` = `GpuPreference=2;` (string table).
- Camada de compatibilidade por .exe em `AppCompatFlags\Layers` (string table).
- Prioridade alta automática para jogos abertos → comportamento **estimado** (o original tem `set_game_boost_actions`).
- Vibrância digital por jogo (`set_game_vibrance`) **não incluída** (depende de bibliotecas da NVIDIA/AMD).

## Atualizações
`winget upgrade --id <id>` silencioso (fonte: strings "winget upgrade --id", "winget list").
Instalação de drivers NVIDIA/AMD pelo servidor do original **não incluída** (depende do serviço online deles).

## Verificação das medições e dos ajustes (`--verify <arquivo>`)
O app tem um modo que só lê (não altera nada) e grava um relatório com cada medição e o valor atual
de cada chave/serviço/comando de cada ajuste. Rodado neste PC (sem administrador):
- CPU: a leitura global da biblioteca `sysinfo` dava **0%** neste Windows em português (contador de
  desempenho com nome traduzido). Corrigido: o app mede a CPU direto no Windows (`GetSystemTimes`).
- RAM, disco, processos, ping (conexão TCP real até 1.1.1.1), DNS (consulta UDP real), planos de energia,
  hardware, inicialização, apps da Loja, atualizações do winget, tamanhos da limpeza e jogos Steam: leituras reais.
- Ajustes: 118 lidos → 42 aplicados, 67 não aplicados, 5 parciais, 1 sem suporte (AMD ULPS num PC NVIDIA/Intel),
  3 que só dão para ler como administrador. Nenhum ajuste é de enfeite: cada um lê e grava um valor real.
- Corrigido nesta revisão:
  - Leituras do `powercfg` procuravam a palavra "AC", que não existe no Windows em português; agora leem os dois
    últimos valores hexadecimais e usam `/qh` (inclui configurações ocultas, como o estacionamento de núcleos).
  - `bcdedit` e `Get-MMAgent` sem administrador falhavam em silêncio e apareciam como "aplicado"; agora mostram
    "Abra como admin para ler".
  - Ajuste automático do TCP lido por `Get-NetTCPSetting` (não depende do idioma).
  - "Efeitos visuais para desempenho" agora grava a máscara `UserPreferencesMask = 9c32078012000000` e
    `FontSmoothing = 2` (valores da tabela do original), além de `VisualFXSetting = 3` (**estimado**).
    Antes só gravava `VisualFXSetting`, o que sozinho não muda os efeitos.

## Ajustes adicionados no estudo da tabela interna (versão 1.2)
Fonte: tabela de definições na seção .rdata do original, onde as chaves aparecem logo antes do id de cada ajuste
(regiões em torno de 0x140edd58a e 0x140ee0980), e títulos das traduções `tweaks.items`.
- Placa de rede: RSS, LSO/checksum, RSC (cmdlets `Set-NetAdapterRss/Lso/Rsc`), buffers de recebimento no máximo
  (`*ReceiveBuffers` = `NumericParameterMaxValue`), `*InterruptModeration` = 0, `*EEE` = 0, economia de energia da placa desligada.
  Placas sem o recurso (ex.: Wi-Fi sem RSS) aparecem como "Indisponível neste PC".
- Energia: `PERFEPP` = 0 (preferência de desempenho da CPU); `PlatformAoAcOverride` = 0 (Modo de Espera Moderno).
- Tarefas agendadas desativadas: Compatibility Appraiser, ProgramDataUpdater, CEIP Consolidator e UsbCeip, Autochk Proxy,
  Feedback DmClient, DiskDiagnosticDataCollector, GatherNetworkInfo, Device Information\Device, Maps (Update/Toast),
  FamilySafetyMonitor/RefreshTask.
- Serviços "sob demanda" (início 3, como diz o título do original): DusmSvc, LanmanServer, CscService, SharedAccess.
  Desativados (4): PcaSvc, WMPNetworkSvc, HomeGroupListener/Provider, TabletInputService.
- Políticas: WindowsAI `DisableClickToDo`, Paint `DisableCocreator/ImageCreator/GenerativeFill`, Edge `ComposeInlineEnabled`=0,
  NVIDIA FTS `EnableRID44231/64640/66610`=0, AppCompat `DisableInventory/DisableUAR/DisablePCA`, System `EnableCdp`=0,
  `EnableSmartScreen`=0, `DisableAcrylicBackgroundOnLogon`, SettingSync, AppPrivacy (6 permissões = 2), Device Metadata,
  Defender Spynet (`SubmitSamplesConsent`=2, `SpynetReporting`=0), `DisableWpbtExecution`, Connect `AllowProjectionToPC`=0,
  WindowsInkWorkspace, `SettingsPageVisibility`="hide:home", `NoLockScreen`, `WindowArrangementActive`="0",
  `HubMode`/`LaunchTo`/Galeria, `Start_AccountNotifications`=0, contadores de desempenho (PerfOS/PerfDisk/PerfProc).
- Valores **estimados** (não estavam no texto, só a chave): o número exato de alguns DWORDs segue o padrão do Windows para
  "desligado" (0) ou "forçar negação" (2).
