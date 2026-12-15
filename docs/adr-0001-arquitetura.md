# ADR-0001 — Arquitetura, coleta de portas e semântica das ações

Status: aceito (v1.0.0, 2026-12-15)

## Contexto

O app precisa listar processos que escutam em portas com consumo e permitir
controlá-los sem matar a referência visual (mockup “RouterPort Manager”, que
incluía roteador/NAT/UPnP). O ambiente de desenvolvimento é Linux/Wayland;
macOS e Windows são suportados por coleta equivalente.

## Decisões

1. **Uma dependência de UI**: `gpui-kit = 1.0.0` (reexporta GPUI + componentes +
   ícones). Build padrão **Wayland-only**
   (`default-features = false`, features `gpui-pre, component, assets`) porque
   o dev environment não tem `libxkbcommon-x11-dev`; X11 é opt-in documentado.
   Exige Rust ≥ 1.100.1 (o `gpui-macros` do kit usa `str::trim_prefix` estável).
2. **Métricas via `sysinfo`**, portas por plataforma (nada de dependência de
   parsing de rede nova):
   - Linux: `/proc/net/{tcp,tcp6,udp,udp6}` + mapa inode→PID por `/proc/*/fd`
     (+ threads/UID/estado de `/proc/<pid>/{status,stat}`).
   - macOS: `lsof -iTCP/-iUDP -F pcn`.
   - Windows: `netstat -ano -p TCP/UDP`.
3. **Semântica das ações** (o coração do pedido):
   - *Terminar* = `SIGTERM`; o processo **permanece na lista como Parado** com
     comando/pasta/porta salvos e pode ser iniciado de novo.
   - *Matar* = `SIGKILL` (+ confirmação); **remove da lista** (só volta se a
     varredura o vir de novo escutando).
   - *Pausar* = `SIGSTOP`/`SIGCONT` (a porta continua ocupada); no Windows,
     erro explícito.
   - *Mudar porta*: impossível num processo rodando; terminamos e reiniciamos
     com `PORT` e/ou argumentos de porta detectados do comando original
     (regra pura testada em `core/restart_command.rs`). O diálogo declara a
     estratégia antes de confirmar.
4. **Apelidos de projeto**: derivação determinística da pasta de trabalho —
   manifestos (`package.json`, `Cargo.toml`, `pyproject.toml`, `go.mod`,
   `composer.json`), remote git, nome da pasta, script principal — nessa ordem,
   com genéricos (`server`, `main`, `~/projects`) ignorados nas fontes fracas.
   Apelido manual é persistido por chave `pasta+comando` na configuração.
5. **Honestidade de dados**: tráfego é do sistema (bytes por processo exige
   eBPF); por processo mostramos conexões estabelecidas. NAT/UPnP/roteador do
   mockup foram cortados em vez de simulados.

## Consequências

- Sem root no Linux, portas de outros usuários são invisíveis (limitação do
  kernel) — o app avisa na barra lateral.
- Reinstalar/reiniciar depende das convenções `PORT`/`--port` do programa.
- Custo: `sysinfo` + `serde`/`serde_json` (config e manifesto) e `libc`
  (sinais) — justificadas por métricas multiplataforma, configuração
  persistida e ausência de equivalente seguro em `std` para sinais.
