# Changelog

## Unreleased

- Nome definido como **PortoCraft** e identidade visual criada (`assets/icon.svg`, `assets/logo.svg`, `assets/logo-dark.svg`): arco de guarita/porto com pilares-porta escutando. Binário renomeado para `portocraft`; configuração e logs passam para `~/.config/portocraft/` e `~/.cache/portocraft/`.

## 1.0.0 — 2026-12-15

Primeira versão completa.

### Funcionalidades

- Listagem de processos escutando em portas (TCP/UDP) com coleta contínua:
  Linux via `/proc` (+ threads, arquivos abertos, conexões, usuário),
  macOS via `lsof`, Windows via `netstat`; métricas de CPU/RAM via `sysinfo`.
- Classificação de runtimes web: Node, npm, pnpm, Yarn, Bun, Deno, npx, Python,
  Go, Docker, Nginx, Apache, Caddy, Java, PHP, Ruby, .NET, Rust, bancos,
  Next.js e Vite.
- Consumo por processo (CPU, memória, threads, arquivos, conexões TCP, tempo
  ativo) e do sistema (CPU/RAM, uptime, banda agregada com gráfico em tempo real).
- Filtros: busca textual, somente web, mostrar parados, mostrar sem porta;
  ordenação por coluna; colunas da tabela configuráveis e persistidas.
- Ações por processo: Pausar/Retomar (`SIGSTOP`/`SIGCONT`), Terminar
  (`SIGTERM`, mantém na lista como Parado e permite reiniciar), Matar
  (`SIGKILL`, sai da lista), Mudar porta (termina e reinicia com `PORT`/`--port`),
  Detalhes completos, abrir `http://127.0.0.1:<porta>`, novo processo com captura
  de saída em arquivo de log.
- **Apelidos de projeto** automáticos: `package.json`, `Cargo.toml`,
  `pyproject.toml`, `go.mod`, `composer.json`, remote git, pasta do projeto e
  script principal; apelido manual persistido por processo
  (ex.: `retrocraft`, `mega-robotz`).
- Páginas: Painel Principal, Monitor de Tráfego, Logs do Sistema e Configurações.
- 23 testes automatizados (classificação, filtros, troca de porta, parsers de
  portas/manifestos, detecção de apelido, estado Terminar/Matar).

### Limitações registradas

- Tráfego por processo não é exposto pelo sistema sem eBPF: gráfico é do sistema.
- Pausar indisponível no Windows. Trocar porta depende de o processo aceitar
  `PORT`/`--port`. Sem root no Linux, portas de outros usuários são invisíveis.
- NAT/UPnP/roteador do mockup de referência não implementados (foco local).
