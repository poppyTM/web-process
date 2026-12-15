# AGENTS.md — portocraft

Padrão de engenharia do usuário (nomes completos sem abreviação, funções de um
propósito, comentários só do porquê) + regras locais:

- `src/core/` é puro: sem I/O, sem GPUI, sem `sysinfo`. Toda regra nova de
  negócio nasce aqui com teste em `#[cfg(test)]` no mesmo arquivo.
- `src/infrastructure/` é a única fronteira com o sistema (processos, sinais,
  arquivos). Nada de `std::process::Command` nem leitura de `/proc` fora daqui.
- `src/features/process_manager/` é cliente do núcleo: estado guarda a lista e
  executa comandos (`terminate`, `kill`, `pause`, `resume`, `restart`,
  `spawn_new_process`); a view só chama comandos e mostra o resultado.
- Proibido `.unwrap()`/`.expect()` fora de testes. Erro carrega o que houve,
  onde e como corrigir.
- `unsafe`: somente `libc::kill`, `libc::geteuid` e `libc::localtime_r`, com
  comentário `SAFETY:` — waiver em `.prumo/escape-hatches.json`. Não adicionar
  outro `unsafe` sem registrar waiver novo.
- Nunca inventar dado de sistema: tráfego por processo não existe sem eBPF
  (mostrar o do sistema), pausar no Windows não existe (devolver erro claro),
  trocar porta é reiniciar com `PORT`/`--port` (nunca fingir troca a quente).
- Antes de entregar: `cargo fmt --all`, `cargo test`,
  `cargo clippy --all-targets -- -D warnings`.
- `Cargo.toml` padrão é Wayland-only
  (`gpui-pre + component + assets`); X11 é opt-in com `libxkbcommon-x11-dev`.
