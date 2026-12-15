<img src="assets/icon.svg" width="64" height="64" alt="">

# PortoCraft

Gerenciador de processos web e portas para desktop, feito em **Rust + GPUI + GPUI Kit**
([longbridge/gpui-kit](https://github.com/longbridge/gpui-kit)), no layout do mockup
“RouterPort Manager”: barra lateral, cards de resumo, tabela de processos/portas,
gráfico de tráfego e log de atividade.

Ele lista o que está **escutando em portas nesta máquina** — npm, pnpm, yarn, bun,
npx, deno, node, python (Flask/Uvicorn/Django…), Go, Docker, Nginx, Apache, Caddy,
Java, PHP, Ruby, .NET, Rust, Next.js, Vite, bancos de dados — com consumo de
CPU/RAM/threads/conexões, filtros, colunas configuráveis e controle total do processo.

## Instalação (one-liner)

Baixa a última release do
[GitHub](https://github.com/poppyTM/web-process/releases/latest), confere o
`SHA256SUMS`, instala o binário e cria o atalho (menu de aplicativos no Linux,
área de trabalho + menu iniciar no Windows):

```bash
# Linux (binário em ~/.local/bin/portocraft)
curl -fsSL https://raw.githubusercontent.com/poppyTM/web-process/main/install.sh | bash
```

```powershell
# Windows (PowerShell — binário em %LOCALAPPDATA%\Programs\PortoCraft)
irm https://raw.githubusercontent.com/poppyTM/web-process/main/install.ps1 | iex
```

Para uma versão específica: `bash install.sh v0.01` (ou baixe o pacote em
[Releases](https://github.com/poppyTM/web-process/releases) e extraia na mão).

## Como rodar (do código)

Pré-requisitos:

- **Rust 1.100.1 ou mais novo** (o gpui-kit 1.0 usa API estabilizada no 1.100):
  `rustup update stable`
- Linux Wayland: `libwayland-dev libxkbcommon-dev libfontconfig-dev libssl-dev libzstd-dev`
  (equivalentes na sua distro). Para X11, some `libxkbcommon-x11-dev` e adicione a
  feature `"x11"` em `Cargo.toml` (ver limitações).

```bash
cargo run            # desenvolvimento (dependências do GPUI já otimizadas no perfil dev)
cargo build --release
./target/release/portocraft
```

Na primeira abertura ele varre a máquina em segundos. Rode com `sudo`/`root` se
quiser ver e controlar portas de processos de **outros usuários** no Linux
(sem isso, processos alheios aparecem sem porta — limitação do `/proc`, não do app).

## O que dá para fazer

### Ver

- **Processos e portas**: nome amigável, porta local, protocolo (TCP/UDP), endereço
  de bind, status (Rodando/Pausado/Parado).
- **Consumo**: CPU %, memória (bytes e % do total), threads, arquivos abertos e
  conexões TCP estabelecidas (Linux), tempo ativo desde a inicialização.
- **Sistema**: CPU e RAM totais, uptime, host; **banda do sistema** (download/upload
  em Mb/s) com gráfico em tempo real e página “Monitor de Tráfego” com picos e
  totais da sessão.
- **Detalhes** (botão ⓘ ou linha): PID, PID pai, executável, linha de comando
  completa, diretório de trabalho, usuário, início, estado real no sistema e a
  **saída capturada** de processos iniciados pelo app.

### Filtrar e configurar

- Busca por nome, apelido, PID, porta, comando, executável ou pasta.
- Interruptores na barra lateral: **Somente web**, **Mostrar parados**,
  **Mostrar sem porta**. Clique no título da coluna para ordenar.
- Página **Configurações**: quais colunas aparecem na tabela, filtros padrão e
  intervalo de atualização (1s/2s/5s/10s). Tudo é salvo na hora em
  `~/.config/portocraft/config.ron` e reaplicado na próxima abertura.
  Um `config.json` antigo é lido uma vez e gravado de novo como `config.ron`.

### Agir em cada processo

| Ação | O que faz | Fica na lista? |
|---|---|---|
| **Pausar/Retomar** | `SIGSTOP`/`SIGCONT` — congela sem fechar a porta | sim (Pausado) |
| **Terminar** | `SIGTERM` (encerramento educado) | **sim, como Parado** — botão ▶ inicia de novo com o mesmo comando/pasta/porta salvos |
| **Matar** | `SIGKILL` (forçado, pede confirmação) | não, finaliza e sai |
| **Mudar porta** | termina e reinicia já na nova porta (ver abaixo) | sim, com a nova porta |
| **Reiniciar** | em processo parado: inicia de novo (mesma porta) | sim |
| **Abrir no navegador** | `http://127.0.0.1:<porta>` | — |

- **Novo Processo** (topo): comando + pasta + porta opcional. A saída
  (stdout/stderr) vai para `~/.cache/portocraft/logs/` e pode ser lida em
  **Detalhes → Ver saída** e na página **Logs**. Aspas são respeitadas;
  shell/pipes/redirecionamento **não** são interpretados.

### Mudar porta — como funciona (honesto)

Um processo em execução não troca a porta no ar. Ao confirmar, o app **termina o
processo e o inicia de novo** aplicando a nova porta do jeito que o comando
original usa: troca valores em `--port N`, `--port=N`, `-port`, `-p N`, `PORT=N`,
argumento numérico igual à porta atual (ex.: `python -m http.server 8000`) e
tokens `:PORTA`; e sempre exporta a variável `PORT=<nova>`. O diálogo mostra a
estratégia detectada antes de confirmar. Se o programa não aceitar nenhuma
dessas convenções, ele volta na porta antiga — o log de saída mostra o erro.

### Apelidos dos projetos (retrocraft, mega-robotz…)

Cada processo ganha um **apelido** — o nome do projeto — detectado automaticamente,
nesta ordem:

1. `package.json` → campo `name` (escopo `@raillen/retrocraft` vira `retrocraft`)
2. `Cargo.toml` → `[package] name`; `pyproject.toml` → `[project] name`;
   `go.mod` → `module …`; `composer.json` → `name`
3. Repositório git → nome do remote (`…/polycraft.git` → `polycraft`)
4. Nome da pasta do projeto (pasta atual do processo)
5. Arquivo principal do comando (`retrocraft.py` → `retrocraft`; `server.js`/`main.py` são ignorados por serem genéricos)

O apelido vira o **nome principal na tabela**, entra na busca e aparece em
**Detalhes → Apelido** com a origem (“detectado via package.json”).

Se a detecção errar, use **Detalhes → Definir apelido** para gravar o seu
(e um clique remove o manual e volta ao detectado). Apelidos manuais ficam
salvos na configuração, por pasta+comando, e valem também após reiniciar.

## Limitações conhecidas

- **Linux sem root**: portas de processos de outros usuários não são visíveis
  (o kernel esconde os FDs). O app avisa no rodapé da barra lateral.
- **Tráfego por processo**: o Linux não expõe bytes trafegados por processo sem
  eBPF/root. O gráfico é do **sistema**; por processo mostramos conexões
  estabelecidas. Nada é inventado.
- **Pausar no Windows**: não há `SIGSTOP` equivalente; pausar falha com explicação
  (use Terminar, que mantém o processo na lista).
- **Trocar porta** depende de o programa aceitar `PORT`/`--port` (ver acima).
- **X11 no Linux** exige `libxkbcommon-x11-dev` + feature `"x11"`; o padrão do
  projeto é **Wayland-only** (`gpui-pre + component + assets`), que é a sessão
  usada no desenvolvimento.
- **Roteador/NAT/UPnP do mockup não foram implementados**: o foco é a máquina
  local (dados reais do sistema). Os cards de “roteador” viraram dados locais
  verdadeiros (portas escutando, banda, conexões, sistema).

## Estrutura

```text
src/
├── main.rs                     composição: abre a janela GPUI
├── core/                       regras puras (sem I/O, sem framework)
│   ├── process_record.rs       processo, porta, protocolo, status
│   ├── process_kind.rs         classifica npm/pnpm/bun/deno/python/…
│   ├── project_nickname.rs     apelidos: parsers de manifestos e regras
│   ├── filter_criteria.rs      busca, filtros, ordenação, nome amigável
│   ├── restart_command.rs      montar reinício e trocar porta, dividir comando
│   ├── visible_columns.rs      colunas da tabela
│   └── app_configuration.rs    configuração persistida (JSON)
├── infrastructure/             fronteiras com o sistema
│   ├── system_snapshot.rs      coleta (sysinfo) + throughput de rede
│   ├── port_discovery.rs       portas/threads/usuário (/proc, lsof, netstat)
│   ├── project_nickname_discovery.rs  lê manifestos da pasta do processo
│   └── process_control.rs      sinais, spawn destacado, arquivos de log
└── features/process_manager/   estado + comandos + tela GPUI
    ├── managed_processes.rs    mantém parados na lista, Terminar/Matar/Pausar…
    ├── process_manager_view.rs toda a interface
    └── formatting.rs           bytes, duração, datas/horas locais
```

## Desenvolvimento

```bash
cargo test                       # 23 testes (regras puras + parsers + detecção de apelido)
cargo clippy --all-targets -- -D warnings
cargo fmt --all
```

Decisões e justificativas em [`docs/adr-0001-arquitetura.md`](docs/adr-0001-arquitetura.md).
Regras do projeto em [`AGENTS.md`](AGENTS.md). Histórico em [`CHANGELOG.md`](CHANGELOG.md).
