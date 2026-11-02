# Postgres do Game-Fut

O banco roda em Docker na máquina da rede local, porque o PC de desenvolvimento não roda Docker. O backend, neste PC, se conecta a ele pela rede.

## Subir o banco (na máquina com Docker)

1. Copie a pasta `infra/postgres/` para a máquina. Os arquivos `.sh` precisam continuar com fim de linha LF; não edite pelo Bloco de Notas.
2. Crie o `.env` a partir do exemplo e troque todos os valores:
   ```
   cp .env.example .env
   ```
   Gere as três senhas em hexadecimal: só letras de a a f e números, o que não quebra a URL de conexão do backend. Senhas com `+`, `/`, `@` ou `=` precisariam ser codificadas na URL.
   - Linux: `openssl rand -hex 24`
   - Windows (PowerShell): `$b = New-Object byte[] 24; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b); ($b | % { $_.ToString('x2') }) -join ''`
3. Suba o container:
   ```
   docker compose up -d
   docker compose ps        # o serviço "db" deve ficar "healthy"
   docker compose logs db   # deve mostrar o script 01-roles.sh rodando na primeira vez
   ```

O script `init/01-roles.sh` cria o banco `gamefut` e dois papéis:

| Papel | Uso |
|---|---|
| `gamefut_migrator` | Dono do schema. Roda as migrations. |
| `gamefut_app` | Usado pela aplicação. Só lê e escreve dados. |

Ele só roda na **primeira** subida, quando o volume está vazio. Para rodar de novo, é preciso apagar o volume `gamefut_pgdata`, o que **apaga todos os dados**.

## Proteger o acesso

- **IP fixo:** reserve o IP da máquina no roteador (reserva de DHCP).
- **Firewall da máquina:** a porta 5432 deve aceitar só o IP do PC de desenvolvimento.
  - **Linux:** o Docker abre as portas publicadas por conta própria e passa por cima do `ufw`, então regras do `ufw` não restringem o container. Use a cadeia `DOCKER-USER`, que o Docker respeita:
    ```
    sudo iptables -I DOCKER-USER -p tcp -m conntrack --ctdir ORIGINAL --ctorigdst <IP-da-maquina> --ctorigdstport 5432 ! -s <IP-do-PC> -j DROP
    ```
    O `conntrack` faz a regra valer só para conexões ao `<IP-da-maquina>:5432`, sem afetar outros containers que usem a porta 5432 internamente. O `--ctdir ORIGINAL` é obrigatório: sem ele, a regra também descarta as respostas do Postgres (que saem do IP do container) e nenhuma conexão completa.
    Essa regra se perde ao reiniciar a máquina; para torná-la permanente, use o `iptables-persistent` (Debian/Ubuntu) ou o equivalente da sua distribuição.
  - **Windows (Docker Desktop):** no PowerShell como administrador:
    ```
    New-NetFirewallRule -DisplayName "Game-Fut Postgres" -Direction Inbound -Protocol TCP -LocalPort 5432 -RemoteAddress <IP-do-PC> -Action Allow
    ```
    O Docker Desktop pode ter criado regras próprias liberando tudo. Confira em "Firewall do Windows > Regras de entrada" e desative as que liberam a 5432 para qualquer endereço.
- **Roteador:** não crie redirecionamento de porta para a 5432. O banco nunca fica aberto para a internet.
- **TLS:** pendente. Antes de guardar contas de verdade ou de sair da rede local, ligue o TLS com um certificado autoassinado e use `sslmode=verify-ca` na conexão (`brain/SECURITY.md`).

## Testar do PC de desenvolvimento

No PowerShell:
```
Test-NetConnection <IP-da-maquina> -Port 5432
```
`TcpTestSucceeded : True` quer dizer que a porta está acessível. Depois disso, preencha o `back-game/.env` a partir do `back-game/.env.example`.
