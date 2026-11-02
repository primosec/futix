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

1. **Banco:** Postgres 18 instalado no Windows; siga `infra/postgres/local/README.md`. A configuração com Docker em `infra/postgres/` fica para quando o jogo for para um servidor.
2. **Backend:** copie `back-game/.env.example` para `back-game/.env` e preencha com as senhas dos papéis do banco.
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

## Importar a base da EA

Dentro de `back-game/`, com o arquivo da EA em `players/`:

```
cargo run --bin import_ea -- ..\players\male_players.csv
```

Converte os jogadores para o modelo do jogo e mostra, por posição, a diferença entre o overall calculado e o da EA. Ainda não grava no banco.

## Simular temporadas

Dentro de `back-game/`, com o arquivo da EA em `players/`:

```
cargo run --release --bin simulate_league -- ..\players\male_players.csv "Premier League" 1 20
```

Argumentos: arquivo, liga (como está na base da EA), semente e número de temporadas seguidas. Cada temporada segue o calendário do jogo: liga de segunda a sábado, copa com os 8 primeiros do turno nos 3 últimos domingos (com pênaltis), escalação da IA, cansaço, lesões, evolução por XP, falta de ritmo, uma revelação da base por clube, idade e aposentadoria, a economia (renda dos jogos, despesas, prêmios e verba fixa inversa à força) e o leilão diário, com a semana de preparação. Os jogadores das outras ligas da base são o exterior do leilão.

Mostra:
- médias por jogo, resultados e o efeito das táticas;
- a condição dos titulares, as lesões e o rodízio por posição;
- a evolução dos jogadores, a falta de ritmo, as revelações e as aposentadorias;
- a copa: pênaltis e títulos por posição no turno;
- o leilão: lotes vendidos por faixa, preços, vendas da IA, dispensas e as contratações mais caras;
- o dinheiro e as contratações por posição final;
- o resumo de cada temporada e a tabela média.

É a ferramenta de calibração do motor e das regras.

## Verificação do backend

Dentro de `back-game/`, nesta ordem:

```
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo nextest run
cargo build
```
