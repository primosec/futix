# Game-Fut

Manager de futebol *full tactics* para jogar com amigos, no navegador (PWA).

## Estrutura

| Pasta | Conteúdo |
|---|---|
| `back-game/` | Backend em Rust (Tokio, Axum, SQLx) |
| `front-game/` | Frontend em React + Vite + TypeScript (ainda não criado) |
| `infra/postgres/` | Banco PostgreSQL 18 em Docker, para a máquina da rede |
| `docs/` | Decisões de design do jogo (local, fora do git) |
| `brain/` | Padrões de engenharia e segurança (local, fora do git) |
| `players/` | Base de jogadores da EA FC 25 (local, fora do git) |

## Configuração

1. **Banco:** siga `infra/postgres/README.md` na máquina com Docker.
2. **Backend:** copie `back-game/.env.example` para `back-game/.env` e preencha com o IP e as senhas do banco.
3. **Rust:** a versão está fixada em `back-game/rust-toolchain.toml`. O primeiro comando `cargo` dentro da pasta baixa essa versão se ela ainda não estiver instalada.

## Verificação do backend

Dentro de `back-game/`:

```
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo build
```
