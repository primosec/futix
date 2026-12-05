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
| `players/` | Base de jogadores da EA (local, fora do git) |
| `assets/` | Dados locais do Brasileirão (fora do git) |

## Configuração

1. **Banco:** Postgres 18 instalado no Windows; siga `infra/postgres/local/README.md`. A configuração com Docker em `infra/postgres/` fica para quando o jogo for para um servidor.
2. **Backend:** copie `back-game/.env.example` para `back-game/.env` e preencha com as senhas dos papéis do banco. O papel de teste (`TEST_DATABASE_URL`) é criado pelo `infra/postgres/local/test-role.ps1`.
3. **Migrations:** dentro de `back-game/`, `sqlx migrate run --database-url <MIGRATOR_DATABASE_URL>` (detalhes em `infra/postgres/local/README.md`). O código confere as consultas contra o banco migrado na compilação.
4. **Rust:** a versão está fixada em `back-game/rust-toolchain.toml`. O primeiro comando `cargo` dentro da pasta baixa essa versão se ela ainda não estiver instalada.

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
| `POST /v1/auth/register` | Cadastro com o código do convite, e-mail, nome do técnico e senha; já entra logado (`201` + cookie de sessão) |
| `POST /v1/auth/login` | Entra com e-mail e senha (`200` + cookie); 5 tentativas sem sucesso bloqueiam o e-mail por 15 minutos, e 30 tentativas de login ou cadastro bloqueiam o endereço por 15 minutos (`429`) |
| `POST /v1/auth/logout` | Encerra a sessão (`204`) |
| `POST /v1/auth/logout-all` | Encerra todas as sessões do usuário, em todos os aparelhos (`204`) |
| `GET /v1/me` | Usuário logado |
| `GET /v1/me/trophies` | Galeria do técnico logado: os títulos de todas as ligas, com o clube em que cada um foi ganho |
| `POST /v1/invites` | Cria um convite (só administrador) |
| `GET /v1/catalog/leagues` | Ligas da base, com quantos clubes faltam em cada divisão se ela for a liga de origem |
| `GET /v1/catalog/leagues/{league}/teams` | Times de uma liga da base, do mais forte para o mais fraco |
| `GET /v1/editor/players`, `POST /v1/editor/players` | Editor de jogadores (só administrador): busca no catálogo por parte do nome, liga e time (`limit` até 100, `offset`); cria um jogador do zero, com teto opcional e ficha opcional |
| `GET /v1/editor/players/{player_id}`, `PUT`, `DELETE` | Um jogador do catálogo com o teto e quantas ligas já têm cópia; troca todos os dados de uma vez; exclui só o criado no editor que nenhuma liga copiou |
| `GET /v1/leagues`, `POST /v1/leagues` | Ligas do usuário; cria uma liga (nome, modo `real` ou `base` e liga de origem) com Série A e Série B de 20 clubes e devolve o código; cada jogador é dono de até 3 ligas (`409 league_limit`) |
| `POST /v1/leagues/join` | Entra numa liga pelo código |
| `GET /v1/leagues/{id}` | Uma liga (só para quem é membro), com o estado e, depois da montagem, o número da temporada, o início da preparação e a segunda da estreia |
| `DELETE /v1/leagues/{id}` | O criador encerra a liga: ela é apagada com clubes, jogadores, temporadas, jogos, mercado, cofre e títulos |
| `GET /v1/leagues/{id}/preparation` | Prévia: a segunda da estreia se a preparação começar agora e quantos dias ela terá (de 1 a 7) |
| `POST /v1/leagues/{id}/preparation` | O criador encerra a montagem e inicia a preparação; a estreia é a segunda seguinte. As duas divisões precisam ter 20 clubes. Cada clube recebe uma revelação da base, os clubes sem técnico ficam com 26 jogadores, e os jogos da temporada são sorteados e guardados com as datas |
| `GET /v1/leagues/{id}/matches` | Jogos da temporada por data e hora, com placar dos já jogados e filtros `season`, `division` e `club_id`; os da copa ficam sem clubes até o fim do turno. Sem `season`, a temporada atual |
| `GET /v1/leagues/{id}/standings` | Classificação das duas divisões (pontos, vitórias, saldo, gols pró, confronto direto e sorteio), da temporada atual ou da temporada `season` |
| `GET /v1/leagues/{id}/matches/{match_id}` | Uma partida: depois de jogada, as estatísticas (chances, finalizações no gol, posse) e os lances (gols, lesões, substituições e mudanças de tática). A escalação e a tática de um lado só aparecem para o técnico dele ou se for o último jogo daquele clube |
| `GET /v1/leagues/{id}/clubs/{club_id}/last-match` | Estudo do rival: o último jogo oficial do clube, com a escalação e a tática |
| `GET /v1/leagues/{id}/scorers` | Artilharia da temporada (ou de `season`): os 20 com mais gols de uma competição (`competition` `league` ou `cup`, `division` 1 ou 2), com as assistências |
| `GET /v1/leagues/{id}/titles` | Campeões de cada temporada encerrada (Série A, Série B e copa), com o técnico do clube naquele dia |
| `GET /v1/leagues/{id}/clubs` | Clubes da liga, com divisão, técnico, tamanho do elenco e força |
| `POST /v1/leagues/{id}/clubs` | Completa uma divisão com um time da base (só o criador, na montagem) |
| `GET /v1/leagues/{id}/clubs/{club_id}`, `PUT` | Um clube; o `PUT` troca o clube por outro time da base (só o criador, na montagem, e só se o clube não tiver técnico) |
| `POST /v1/leagues/{id}/clubs/{club_id}/claim` | O técnico assume um clube livre (um por técnico). Na preparação depois de uma temporada, quem já tem clube troca por um livre, e o antigo fica com a IA |
| `GET /v1/leagues/{id}/clubs/{club_id}/players` | Elenco do clube por posição: overall, os 7 atributos, condição, lesão e revelação |
| `GET /v1/leagues/{id}/players/{player_id}` | Ficha do jogador: os 7 atributos do jogo, condição, clube atual, os dados da base da EA (nação, time de origem, 29 atributos detalhados, goleiro, pé, altura, peso e estilos) e os jogos, gols e assistências da temporada. O teto fica escondido |
| `GET /v1/leagues/{id}/clubs/{club_id}/lineup`, `PUT` | Escalação do clube (formação, tática, 11 titulares na ordem da formação, banco, limite de cansaço e até 5 ordens de substituição por minuto e placar). Só o técnico vê, a não ser na preparação, e sem escalação salva vem a sugestão da IA. O `PUT` salva (só o técnico, fora da montagem) e fica travado das 19h até o jogo do dia ser jogado |
| `GET /v1/leagues/{id}/friendlies` | Amistosos do clube do técnico na temporada, pedidos e recebidos, com placar, formações e táticas |
| `POST /v1/leagues/{id}/friendlies` | Amistoso de teste na preparação (`opponent_id`): 1 por dia, jogado na hora em casa com a escalação salva ou a sugerida. Devolve placar, posse, chances e gols, e não cansa, não machuca, não dá XP nem conta na tabela |
| `GET /v1/leagues/{id}/clubs/{club_id}/finances` | Cofre do clube (só o técnico): saldo, dinheiro preso em lances e ofertas, disponível, totais da temporada por tipo e o extrato da temporada (saldo anterior, prêmios, verba fixa, ingressos, patrocínio, despesas, compras e vendas) |
| `GET /v1/leagues/{id}/auction` | Leilão do dia: lotes abertos (jogador, origem, lance inicial, mínimo, líder e, se foi posto à venda, o vendedor) e os fechados nas últimas 24 horas |
| `POST /v1/leagues/{id}/auction/lots/{lot_id}/bids` | Lance do técnico (`amount`); o dinheiro fica preso enquanto ele está na frente, e a IA responde na hora até o teto dela |
| `POST /v1/leagues/{id}/clubs/{club_id}/players/{player_id}/sale` | O técnico põe o jogador à venda (`asking_price` opcional): lote de 24 horas pela curva nacional ou pelo preço pedido, se maior; sem lance, ele fica no clube |
| `POST /v1/leagues/{id}/clubs/{club_id}/release` | O técnico dispensa jogadores na preparação e na temporada (mínimo de 15 e proteção de elenco); quem sai fica sem clube e vai para a fila do leilão. Jogador à venda não pode ser dispensado |
| `GET /v1/leagues/{id}/offers` | Ofertas diretas feitas e recebidas pelo clube do técnico: as pendentes e as decididas nas últimas 24 horas |
| `POST /v1/leagues/{id}/offers` | Oferta por um jogador de outro clube (`player_id`, `amount`); o valor e uma vaga ficam presos por até 24 horas, e um clube da IA responde na hora |
| `POST /v1/leagues/{id}/offers/{offer_id}/accept`, `/reject` | O técnico do clube vendedor aceita (o jogador e o dinheiro mudam na hora) ou recusa |
| `POST /v1/leagues/{id}/offers/{offer_id}/cancel` | O comprador retira a oferta pendente |

Erros em `application/problem+json`, com um `code` estável (ex.: `invalid_invite`, `email_taken`, `league_full`, `unsupported_league`) e o `request_id` da requisição. A sessão fica no cookie `__Host-sid` (HttpOnly, Secure, SameSite=Lax).

Escritas (POST, PUT, DELETE) vindas de outro site são recusadas com `403 cross_origin`, pelos cabeçalhos `Sec-Fetch-Site` e `Origin`; origens extras confiáveis (por exemplo, o Vite em outra porta) vão em `APP_TRUSTED_ORIGINS`. Toda resposta leva `nosniff`, `no-store`, `Referrer-Policy`, CSP sem conteúdo ativo e proibição de iframe, e vai compactada em gzip quando o cliente aceita. A senha tem de 12 a 128 caracteres.

## Contrato da API (OpenAPI)

O contrato fica em `back-game/openapi.json` (OpenAPI 3.1), gerado a partir do código com o `utoipa`. Cada rota declara o corpo, os erros possíveis com os `code` de cada um e se precisa da sessão. O front gera os tipos a partir desse arquivo.

Depois de mudar uma rota ou um tipo da API, dentro de `back-game/`:

```
cargo run --bin openapi
```

Um teste compara o arquivo com o código e falha se ele estiver desatualizado.

## Primeiro acesso (convite de administrador)

O cadastro é só por convite. O primeiro convite sai pela linha de comando, dentro de `back-game/`:

```
cargo run --bin invite -- admin
```

O comando mostra o código do convite uma vez (no banco fica só o hash). Ele vale 7 dias e serve para um cadastro. Depois disso, o administrador cria os convites dos amigos pela API (`POST /v1/invites`).

`Ctrl+C` encerra de forma graciosa: para de aceitar conexões, termina as que estão em andamento, espera o agendador terminar o que estiver fazendo e fecha o pool do banco.

## Agendador

O servidor roda junto um agendador que acorda a cada 30 segundos e, no horário de Brasília:
- à meia-noite, fecha os lotes do leilão do dia anterior (o vencedor leva o jogador e paga) e abre os lotes do dia, da preparação até 1 semana antes do fim da temporada; na segunda, cada clube da IA põe à venda o melhor jogador fora dos 18 que esteja há 10 jogos parado;
- a cada tick, fecha os lotes de jogadores postos à venda que completaram 24 horas (o vendedor recebe) e expira as ofertas diretas sem resposta;
- à meia-noite da segunda da estreia, coloca a liga na temporada e corta para 26 os elencos que passaram do limite;
- às 20h de cada dia, joga os jogos do dia com a escalação do técnico (ou a da IA, para clubes sem técnico e técnicos há mais de 3 dias sem entrar), atualiza cansaço, lesões e evolução dos jogadores e deixa descansar quem não jogou;
- em cada jogo, credita o ingresso (80% mandante, 20% visitante) e o patrocínio com o bônus pelo resultado, com 20% a mais na copa; no domingo, cobra as despesas da semana; no último dia, guarda a posição final e os prêmios da liga e da copa para a temporada seguinte;
- depois da rodada 19, monta a copa com os 8 primeiros da Série A, e cada fase seguinte quando a anterior termina;
- à meia-noite da segunda depois da final, faz a virada: caem 4 e sobem 4, todos envelhecem e alguns se aposentam, cada clube recebe uma revelação da base, o cofre recomeça com 20% do saldo, os prêmios e a verba nova, e a liga entra na preparação da temporada seguinte, que estreia na outra segunda. A virada espera o mercado fechar.

Se o servidor ficar fora do ar, ao voltar ele joga os dias atrasados em ordem. Cada dia de cada liga é uma transação, então nada fica pela metade.

## Importar a base da EA

Dentro de `back-game/`, com o arquivo da EA em `players/`:

```
cargo run --release --bin import_ea -- ..\players\male_players.csv --save
```

Converte os jogadores para o modelo do jogo, mostra por posição a diferença entre o overall calculado e o da EA e, com `--save`, grava o catálogo no banco, com os dados da ficha (atributos detalhados, goleiro, pé, altura, peso e estilos). Sem `--save`, só confere. Pode rodar de novo: atualiza os jogadores pelo ID da EA, sem duplicar, e não mexe nos do Brasileirão nem nos que o administrador editou. O catálogo precisa estar no banco para criar ligas.

## Importar o Brasileirão

Dentro de `back-game/`, com os dados do Brasileirão em `assets/brasileirao/dados/` (fora do git; veja o `LEIAME.md` de `assets/brasileirao/`):

```
cargo run --release --bin import_brasileirao -- ..\assets\brasileirao\dados --save
```

Grava no catálogo as ligas "Brasileirão Série A" e "Brasileirão Série B" com os elencos reais e os clubes da Série C e D sem jogadores (eles entram na liga com jogadores `base`). Os 7 atributos saem dos atributos detalhados pelas fórmulas da EA, e o teto sai do potencial de cada jogador. Jogador que já estava no catálogo da EA passa para o clube brasileiro, sem duplicar. Sem `--save`, só confere.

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
cargo sqlx prepare --check
cargo build
```

O `cargo nextest run` inclui o teste do contrato OpenAPI.
