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

## Ferramentas

Instale com `--locked`, para usar as versões de dependência testadas pelos autores (o nextest não instala sem isso):

```
cargo install --locked sqlx-cli --no-default-features --features rustls,postgres
cargo install --locked cargo-nextest
```

## Rodar o backend

Dentro de `back-game/`, com o `.env` preenchido e o banco no ar:

```
cargo run
```

A API sobe em `http://127.0.0.1:8080`:

| Rota | Resposta |
|---|---|
| `GET /healthz` | `200 {"status":"ok"}` se o processo está vivo |
| `GET /readyz` | `200 {"status":"ready"}` se o banco responde; `503` em `application/problem+json` se não |

`Ctrl+C` encerra de forma graciosa: para de aceitar conexões, termina as que estão em andamento e fecha o pool do banco.

## Verificação do backend

Dentro de `back-game/`, nesta ordem:

```
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo nextest run
cargo build
```
