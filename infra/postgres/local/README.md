# Postgres local no Windows (desenvolvimento)

Banco de desenvolvimento instalado direto no Windows, sem Docker. A configuração com Docker em `infra/postgres/` continua valendo para quando o jogo for para um servidor.

Instalação atual: PostgreSQL 18 em `D:\db_postgres`, serviço `postgresql-x64-18`.

## Configurar (uma vez)

1. Gere duas senhas em hexadecimal, uma para cada papel do jogo:
   ```
   $b = New-Object byte[] 24; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b); ($b | % { $_.ToString('x2') }) -join ''
   ```
2. Na raiz do repositório, rode o script com o superusuário `postgres`:
   ```
   & "D:\db_postgres\bin\psql.exe" -U postgres -h localhost -d postgres -f infra\postgres\local\setup.sql
   ```
   Ele pede a senha do `postgres` e depois as senhas de `gamefut_migrator` e `gamefut_app` (cada uma duas vezes). As senhas não aparecem na tela nem ficam no histórico. Se pedir a senha do `postgres` de novo no meio, é a troca para o banco `gamefut`.
3. Num PowerShell **como administrador**, reinicie o serviço para o banco passar a escutar só neste PC:
   ```
   Restart-Service postgresql-x64-18
   ```

O script cria:

| Item | Detalhe |
|---|---|
| Banco `gamefut` | UTF-8, ordenação em português (ICU `pt-BR`), fuso UTC |
| `gamefut_migrator` | Dono do schema. Roda as migrations. |
| `gamefut_app` | Usado pela aplicação. Só lê e escreve dados, com timeouts. Na tabela de controle das migrations (`_sqlx_migrations`), só lê. |
| `listen_addresses` | `localhost`: ninguém da rede consegue se conectar |

## Ligar e desligar

Por padrão o serviço inicia junto com o Windows. Parado, ele consome pouca memória. Para ligar só quando for programar (PowerShell como administrador):

```
Set-Service postgresql-x64-18 -StartupType Manual
Start-Service postgresql-x64-18
Stop-Service postgresql-x64-18
```

## Trocar as senhas dos papéis

Na raiz do repositório:

```
powershell -ExecutionPolicy Bypass -File infra\postgres\local\reset-passwords.ps1
```

O script gera duas senhas novas, grava no banco (`gamefut_app` e `gamefut_migrator`) e atualiza o `back-game/.env`. Ele só pede a senha do `postgres`. As senhas novas não aparecem na tela, no histórico nem na linha de comando. Se o banco recusar a senha do `postgres`, o `.env` não é alterado e dá para rodar de novo.

## Conectar o backend

No `back-game/.env`, use `127.0.0.1` como host e as senhas definidas no passo 2:

```
DATABASE_URL=postgres://gamefut_app:<senha>@127.0.0.1:5432/gamefut
MIGRATOR_DATABASE_URL=postgres://gamefut_migrator:<senha>@127.0.0.1:5432/gamefut
```

## Papel de teste (uma vez)

Os testes de integração do backend criam um banco novo por teste, em UTF-8, e apagam no fim. Para isso existe o papel `gamefut_test`, que só pode criar bancos (não é superusuário e não acessa o banco `gamefut`). Na raiz do repositório:

```
powershell -ExecutionPolicy Bypass -File infra\postgres\local\test-role.ps1
```

O script cria o papel e o banco `gamefut_test` (ou só troca a senha, se já existirem) e grava a `TEST_DATABASE_URL` no `back-game/.env`. Ele só pede a senha do `postgres`, e a senha nova não aparece na tela. Pode rodar de novo quando quiser trocar a senha.

Os bancos de teste se chamam `gamefut_t_...`. Se um teste quebrar no meio, o banco dele é apagado automaticamente por um teste que rodar mais de 1 hora depois.

## Migrations

Dentro de `back-game/`, com o `.env` preenchido (usa o papel `gamefut_migrator`):

```
sqlx migrate run --database-url $env:MIGRATOR_DATABASE_URL
```

No PowerShell, carregue antes as variáveis do `.env` ou cole a URL do `MIGRATOR_DATABASE_URL`. As permissões do `gamefut_app` nas tabelas novas vêm sozinhas (privilégios padrão do `setup.sql`).
