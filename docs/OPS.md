# Operação: backup, métricas, alertas e `/bug`

O que mantém o servidor do teste fechado operável (fase 2.5, B4 em `docs/FASE_2_5.md`). Tudo roda
na própria VPS, menos o repositório do backup, que fica num bucket fora dela. Os arquivos de
configuração estão em `deploy/`. As unidades do systemd saem de `tools/linux_deploy.py`, com os
caminhos da árvore.

| Peça | O que faz | Onde |
|---|---|---|
| TMSrv, DBSrv | gravam métricas em arquivo a cada 15 s; o `DBSrv` também serve `/metrics` da camada `w2db` em `127.0.0.1:9730` | `$W2_METRICS_DIR/w2_tmsrv.prom`, `w2_dbsrv.prom`, `127.0.0.1:9730` |
| w2gm | painel de GM, bot do Discord, worker do `/bug` e `/metrics` das postagens no Discord | `127.0.0.1:8730`, `W2DB_DISCORD_WEBHOOK_FILE` |
| node_exporter | a máquina, as units (`--collector.systemd`) e os `.prom` | `127.0.0.1:9100` |
| Prometheus | coleta e avalia os alertas | `deploy/prometheus/` |
| Alertmanager | manda os alertas para o Discord | `deploy/alertmanager/alertmanager.yml` |
| Grafana | o painel `derust` | `deploy/grafana/` |
| `w2-notify@.service` | aviso no Discord quando uma unit falha | `deploy/bin/w2-notify-discord` |
| pgBackRest | backup completo semanal, diferencial diário, WAL contínuo | `deploy/pgbackrest/`, `deploy/postgres/` |
| `tools/w2db_restore.py` | restauração numa instância separada, conferida | |

## Métricas

**TMSrv e DBSrv:**
- **Como gravam:** cada um tem uma tabela fixa de métricas (`core/ServerMetrics.cpp`) e a grava no
  formato de texto do Prometheus (`common/Metrics.h`). Grava num temporário e renomeia, para o
  coletor nunca ler um arquivo pela metade.
- **Sem `W2_METRICS_DIR`:** nada é gravado.
- **Além da tabela:** cada arquivo leva `<prefixo>_start_time_seconds` e
  `<prefixo>_last_write_timestamp_seconds`. O alerta de servidor parado ou travado olha esta
  última.

| Métrica | |
|---|---|
| `w2_tmsrv_users_online`, `w2_tmsrv_connections` | jogadores no mundo, conexões abertas |
| `w2_tmsrv_tick_seconds_max`, `_total`, `w2_tmsrv_ticks_total` | duração do `ProcessSecTimer`: o pico desde a última gravação e a soma (média = razão das taxas) |
| `w2_tmsrv_packets_total`, `w2_tmsrv_packets_rejected_total{reason}` | pacotes de cliente lidos e recusados (`read`: leitura; `short`: menor que a estrutura) |
| `w2_tmsrv_connections_refused_total`, `w2_tmsrv_logins_rate_limited_total` | recusas da borda de rede por IP (`net/NetGuard.cpp`) |
| `w2_tmsrv_bug_reports_total`, `w2_tmsrv_dbsrv_connected` | `/bug` enviados; conexão com o DBSrv |
| `w2_tmsrv_rejects_total{handler,motivo}` | pedidos de cliente que um handler recusou (abaixo) |
| `w2_dbsrv_accounts_online`, `w2_dbsrv_tmsrv_connected` | contas conectadas; TMSrv conectados |
| `w2_dbsrv_login_failures_total{reason}` | `password`, `no_account`, `locked` (w2db), `blocked` (data), `numeric` |
| `w2_dbsrv_saves_total` | gravações de conta |
| `w2_dbsrv_w2db_failures_total`, `w2_dbsrv_w2db_pending_total` | chamadas ao w2db que falharam; contas que foram para `./w2db_pending` |
| `w2_dbsrv_dupe_suspects_total` | divergências de serial (suspeitas de duplicação) |

**Recusas (`server/tmsrv/core/Rejects.h`):**
- **O que conta:** o `ProcessClientMessage` abre cada pedido de cliente com o nome do handler
  (`Buy`, `UseItem`, `CombineItemLindy`).
  - Uma mensagem da tabela de textos para o próprio jogador conta como recusa, com o nome `_NN_`
    como `motivo` (`Not_Enough_Money`, `Wrong_Combination`). Sucesso, recompensa, aviso e sorteio
    perdido (`CombineFailed`, `Fail_To_Refine`) não contam: o pedido foi aceito.
  - Os outros pontos chamam `TmReject("motivo")`: o uso de item sem efeito (`sem_efeito`), o drop
    desligado, a espera do refino.
  - Um tipo de pacote que nenhum handler trata conta como `handler="sem_handler"`,
    `motivo="tipo_0x..."`: um painel do cliente Global que o servidor 7662 não atende.
- **Limites:** cada pedido conta uma recusa no máximo, a primeira. As séries são limitadas (512 no
  total, 32 motivos por handler; o resto cai em `outro`), para um cliente adulterado não encher o
  Prometheus.
- **Onde ver:** a série aparece na primeira recusa. O painel "Recusas dos handlers" mostra as 10
  maiores, e o alerta `PicoDeRecusas` dispara com mais de 20 recusas iguais em 10 min.

**Camada w2db no `DBSrv` (`127.0.0.1:9730/metrics`, `W2DB_METRICS_ADDR`) e worker `/bug` no `w2gm` (`127.0.0.1:8730/metrics`):**
- `w2db_rpc_requests_total`, `w2db_rpc_errors_total` e `w2db_rpc_duration_seconds` por operação.
- `w2db_pool_connections{state="total|idle"}`, `w2db_queue_inflight`, `w2db_deadlock_retries_total` e `w2db_pruned_orphans_total`.
- `w2db_login_failures_total{reason}`, `w2db_dupe_suspects_total` e
  `w2db_version_conflicts_total`.
- O `/bug`: `w2db_bug_reports_total` e `w2db_bug_reports_limited_total` (no `DBSrv`); `w2db_discord_posts_total`,
  `w2db_discord_post_failures_total` e `w2db_discord_queue` (no `w2gm`).
- Lido do banco na hora da coleta: `w2db_database_up` e o arquivamento do WAL (`pg_stat_archiver`):
  `w2db_wal_archived_total`, `w2db_wal_archive_failures_total` e os horários do último arquivado e
  da última falha.

**Backup:** o `ExecStartPost=` da `w2-backup@<tipo>.service` grava
`w2_backup_last_success_timestamp_seconds{type}`. Esse passo só roda depois de um backup que
terminou bem.

## Alertas

As regras ficam em `deploy/prometheus/rules/derust.yml`, e os testes delas em `derust_test.yml`.

| Grupo | Alertas |
|---|---|
| Servidores | TMSrv ou DBSrv sem gravar métricas há 90 s, arquivo `.prom` ausente, unit `w2-*` em `failed`, tick acima de 250 ms, TMSrv sem DBSrv, muitas conexões recusadas, muitos logins recusados, pico de recusas de um handler (o mesmo `handler` e `motivo` mais de 20 vezes em 10 min) |
| Dados | w2db fora, erros do w2db, falha do DBSrv ao falar com o w2db, gravação pendente, **suspeita de duplicação**, relatos parados na fila do Discord |
| Backup | arquivamento do WAL falhando, nenhum backup em 26 h, nenhum completo em 8 dias, nenhum registro de backup completo |
| Máquina | disco com menos de 10% livre, memória com menos de 10% |

O Alertmanager manda todos para um canal do Discord: os críticos repetem a cada hora, os outros a
cada 4 h, e o aviso de resolvido também vai. Com o w2db fora, os alertas que são consequência
dele ficam em silêncio (`inhibit_rules`).

**Quedas:** toda unit do derust tem `OnFailure=w2-notify@%n.service`. Com o `RestartMode=normal`
padrão, cada queda passa pelo estado `failed`, então cada uma gera um aviso no Discord antes do
reinício. O aviso traz:
- o motivo: código de saída, sinal ou core dump;
- os reinícios;
- as últimas linhas do journal;
- com core dump, o resumo do `coredumpctl`. Instale o `systemd-coredump`; as units têm
  `LimitCORE=infinity`.

Numa queda em laço, a mesma unit só avisa de novo depois de 5 min, e o aviso seguinte diz quantas
quedas ficaram sem aviso. O intervalo entre reinícios também dobra até 5 min (`RestartSteps=`).

**Webhooks:** são dois, um por canal. O endereço é segredo (quem o tem posta no canal), então fica
em arquivo de modo 0600 e nunca no log.
- **Alertas:** `/etc/prometheus/discord-alerts-webhook` para o Alertmanager e
  `/etc/derust/discord-alerts-webhook` para o `w2-notify`.
- **Relatos:** `/etc/derust/discord-bugs-webhook` para o `w2gm` (`W2DB_DISCORD_WEBHOOK_FILE` em `/etc/derust/w2gm.env`).

## `/bug`

O jogador digita `/bug o que aconteceu` (até 127 caracteres) e o relato segue este caminho:
- **TMSrv:** responde "Relato enviado. Obrigado!", limita a 1 relato por minuto por conexão e manda
  a conta, o personagem, o canal e a posição ao DBSrv (`_MSG_DBBugReport`, 0x828).
- **DBSrv:** registra no log e grava diretamente na tabela `bug_reports` do Postgres (limitado a 5 relatos por hora por personagem).
- **w2gm (Discord):** uma tarefa em segundo plano no `w2gm` consulta `bug_reports` a cada 10 s e posta no webhook. O texto do jogador sai escapado, sem
  menção a ninguém (`allowed_mentions` vazio) e sem prévia de link. O relato que o Discord recusa
  volta para a fila; depois de 10 tentativas fica só no banco.

Sem Postgres configurado, o relato fica só no log do DBSrv.

## Backup

O pgBackRest guarda num bucket S3 compatível fora da VPS, com criptografia (`aes-256-cbc`) e arquivamento assíncrono (`archive-async=y`, `spool-path=/var/spool/pgbackrest`):
- **Completo:** um por semana, no domingo às 04:00 (`w2-backup-full.timer`).
- **Diferencial:** nos outros dias (`w2-backup-diff.timer`).
- **Verificação semanal:** `pgbackrest --stanza=w2db verify` toda quarta-feira às 05:00 (`w2-backup-verify.timer`).
- **WAL:** contínuo, pelo `archive_command`. O `archive_timeout = 300` fecha o segmento a cada
  5 minutos quando houve escrita, então a perda máxima numa restauração é de cerca de 5 minutos.
- **Retenção:** 2 backups completos, 7 diferenciais diários e WAL contínuo alinhado aos 7 diferenciais
  (7 dias completos de restauração ponto a ponto).

Para instalar (Debian, Postgres 17):

1. `deploy/postgres/derust.conf` em `/etc/postgresql/17/main/conf.d/`; reinicie o Postgres.
   Enquanto o bucket não existir, o `archive_command` falha e o WAL se acumula em `pg_wal`. Se
   o bucket vier depois, instale com `archive_mode = off`. O `w2-setup-secrets` liga o
   `archive_mode` de novo.
2. `deploy/pgbackrest/pgbackrest.conf` em `/etc/pgbackrest/pgbackrest.conf` (dono `postgres`,
   modo 0640). O bucket, o endpoint e a região podem ficar como `TROQUE-PELO-...`: o
   `w2-setup-secrets` pergunta por eles. No Cloudflare R2, o endpoint é
   `<account id>.r2.cloudflarestorage.com` e a região é `auto`.
3. Os segredos e o resto do backup, com o `w2-setup-secrets` (seção abaixo).

Sem o assistente, os passos são:
1. As chaves e a `repo1-cipher-pass` em `/etc/pgbackrest/conf.d/secrets.conf` (modo 0600, dono
   `postgres`). **Guarde a `repo1-cipher-pass` fora da VPS:** sem ela o backup não abre.
2. `sudo -u postgres pgbackrest --stanza=w2db stanza-create` e depois `check`.
3. `systemctl enable --now w2-backup-full.timer w2-backup-diff.timer w2-backup-verify.timer` e o primeiro completo à
   mão, com `systemctl start w2-backup@full.service`.

O `repo1-bundle=y` junta os arquivos pequenos do Postgres em poucos objetos no bucket. Sem ele,
o primeiro completo de 31 MB levou 6 minutos, um pedido HTTPS por arquivo.

### Segredos

`deploy/sbin/w2-setup-secrets` grava os segredos da VPS, cada um com o dono e o modo 0600 que o
serviço espera, e liga o que depende deles:
- **Backup:** grava o bucket e as chaves e gera a `repo1-cipher-pass`. Ela só aparece na tela na
  primeira vez: guarde-a num gerenciador de senhas e não a cole em chat nenhum. Depois o
  assistente liga o `archive_mode`, cria a stanza, roda o `check`, ativa os timers e faz o
  primeiro completo.
- **Discord:** grava o webhook dos alertas (Alertmanager e `w2-notify`), o webhook do `/bug`
  (`W2DB_DISCORD_WEBHOOK_FILE`) e o bot do w2gm (token, servidor e cargo de GM; `docs/GM.md`).

Enter em branco pula o item e mantém o que já está gravado, então dá para rodar de novo só para
trocar um segredo. Os segredos não passam pela linha de comando. O script fica fora da árvore
`/srv/derust`, que é do usuário `derust`, porque roda como root:

```bash
sudo install -m 0755 -o root -g root deploy/sbin/w2-setup-secrets /usr/local/sbin/
sudo w2-setup-secrets
```

## Restauração

O roteiro roda numa instância separada: outra máquina com o mesmo `pgbackrest.conf` e os segredos,
ou a própria VPS, num diretório novo. Ele não mexe no banco em produção.

```
python3 tools/w2db_restore.py restore --w2db /caminho/do/w2db [--target '2026-12-01 21:30:00-03'] [--keep]
```

O script segue estes passos:
1. Restaura o último estado, ou o instante de `--target`, num diretório novo.
2. Cria lá um `postgresql.conf` mínimo; no Debian a configuração fica fora do backup.
3. Sobe o Postgres só num socket privado e com `archive_mode=off`, para a instância restaurada
   não mandar WAL de volta ao repositório.
4. Espera o fim da recuperação e roda o `w2db check`. As conferências do `check` estão logo abaixo.
5. Desliga a instância. Com `--keep`, deixa a instância no ar e diz como pará-la.

O `w2db check` só lê, e sai com 1 se achar problema. Ele confere:
- que as migrações são as do binário;
- que as vagas dos itens existem;
- que o personagem do item é da própria conta;
- que não há contestação pela própria conta;
- que todo item tem evento no histórico;
- que a última versão guardada é a atual;
- que cada conta carrega e cabe no arquivo do DBSrv.

Ele também mostra a última gravação e o último evento, para conferir contra o instante pedido.

Para voltar o jogo a um backup:
1. Pare o TMSrv, o DBSrv e o w2gm.
2. Restaure com o `pgbackrest restore` padrão no diretório do Postgres, com o Postgres parado
   (`--delta`, e `--type=time --target=...` para um instante).
3. Suba o Postgres e rode o `w2db check`.
4. Suba os serviços.

Para desfazer uma conta só, sem restaurar o banco, use as últimas 20 versões guardadas em
`account_versions`.

## Instalação

Na ordem, depois do Postgres e do pgBackRest acima:

1. **Usuário e árvore:** os servidores rodam num usuário de sistema só deles, sem shell e sem
   sudo. A árvore é dele, e quem opera entra pelo SSH com o próprio usuário:
   ```bash
   sudo useradd --system --home-dir /srv/derust --shell /usr/sbin/nologin derust
   sudo python3 tools/linux_deploy.py /srv/derust --bin <DBSrv e TMSrv> --w2db <w2db> --w2gm <w2gm> --user derust
   sudo chown -R derust:derust /srv/derust
   ```
   Ele monta a árvore e gera as units em `/srv/derust/systemd`. O pacote
   `prometheus-node-exporter` precisa ler `/srv/derust/metrics`, então a árvore não pode ficar
   numa pasta pessoal fechada.
2. `/etc/derust/dbsrv.env` a partir de `systemd/dbsrv.env.example` (modo 0600, com `DATABASE_URL` e `W2DB_METRICS_ADDR=127.0.0.1:9730`). Com o painel de GM
   (`--w2gm`), o `/etc/derust/w2gm.env` e o Caddy, como em `docs/GM.md`. Os webhooks e o bot do
   Discord são gravados pelo `w2-setup-secrets` (seção "Segredos").
   **IP do DBSrv:** o DBSrv descobre o próprio grupo resolvendo o hostname da máquina e
   comparando com os IPs do `serverlist`. No Debian, o `/etc/hosts` liga o hostname a
   `127.0.1.1`; aí o DBSrv não acha o grupo, escreve `Can't get Server Group Index` no log e
   sai, e a unit reinicia em laço. Ligue o hostname ao IP público, o mesmo do `serverlist`:
   ```bash
   echo "<IP público>	$(hostname -f) $(hostname -s)" | sudo tee -a /etc/hosts   # tire a linha 127.0.1.1 do hostname
   getent ahostsv4 "$(hostname)"                                               # tem que mostrar o IP público
   ```
   Se a VPS usa cloud-init, ele refaz o `/etc/hosts` no boot. Para evitar isso, grave
   `manage_etc_hosts: false` em `/etc/cloud/cloud.cfg.d/99-derust-hosts.cfg`.
3. Copie as units e ative-as. O script imprime o comando.
4. **node_exporter:** em `/etc/default/prometheus-node-exporter`, `ARGS="--web.listen-address=127.0.0.1:9100 --collector.systemd --collector.textfile.directory=/srv/derust/metrics"`.
5. **Prometheus:** `deploy/prometheus/prometheus.yml` em `/etc/prometheus/` e as regras em
   `/etc/prometheus/rules/`. Faça-o ouvir só em `127.0.0.1:9090`, com
   `--web.listen-address=127.0.0.1:9090` em `/etc/default/prometheus`.
6. **Alertmanager:** `deploy/alertmanager/alertmanager.yml` em `/etc/prometheus/`, com
   `--web.listen-address=127.0.0.1:9093` e `--cluster.listen-address=`. Ele não carrega sem o
   arquivo do webhook: rode o `w2-setup-secrets` antes.
7. **Grafana:** os arquivos de `deploy/grafana/provisioning/` em `/etc/grafana/provisioning/` e o
   painel em `/var/lib/grafana/dashboards/derust/`. O acesso é pelo HTTPS do proxy, como no painel
   de GM.

8. **Firewall e SSH:** veja a seção abaixo.

## Atualização do cliente Web

O cliente oficial roda no navegador (WebGPU/WASM) via `ws-bridge` em `127.0.0.1:8080` atrás do Caddy
(`deploy/caddy/Caddyfile`). As atualizações de `web/`, `TMProject.{js,wasm}`, `ws-bridge`, servidores
e dashboard Grafana são publicadas com `python3 tools/deploy_prod.py` (ver [`WEBGPU_BROWSER_PORT.md`](WEBGPU_BROWSER_PORT.md)).

## Firewall e SSH

`deploy/nftables/derust.nft` deixa entrar só:
- **80 e 443**, o Caddy: cliente Web (`/`, `/ws`), painel de GM (`/gm`), cadastro (`/registrar/*`), Grafana e certificado;
- **22**, o SSH, só com chave.

Fica tudo local: o `ws-bridge` (8080), o `TMSrv` (8281), o `DBSrv` (7514), a porta de admin dele
(8895) e o `/metrics` dele (9730), o Postgres, o Prometheus, o Alertmanager, o `node_exporter`,
o Grafana e o `w2gm` (8730). Esses serviços já ouvem em 127.0.0.1 ou num Unix socket, e o firewall
é a segunda trava. A política é
descartar o resto, inclusive o encaminhamento.

Por IP, as conexões novas têm limite: na 8281, 5 por segundo com rajada de 20, antes do limite do
próprio TMSrv (NetGuard); na 22, 10 por minuto. O ICMP passa com limite, e o ICMPv6 de que o
IPv6 precisa (neighbor discovery, packet too big) passa sempre.

A tabela é só a `inet derust`: carregar o arquivo de novo troca a tabela sem mexer nas de outros
programas. Para instalar:

```bash
sudo nft -c -f deploy/nftables/derust.nft          # só confere
sudo install -m 0644 deploy/nftables/derust.nft /etc/nftables.conf
sudo systemctl enable --now nftables
sudo nft list table inet derust
```

As conexões já abertas continuam, então a sessão de SSH em uso não cai. Se o sshd ouvir em outra
porta, troque a 22 no arquivo antes. Um firewall do provedor da VPS, se houver, pode repetir a
mesma lista.

**SSH:** `deploy/ssh/derust.conf` vai em `/etc/ssh/sshd_config.d/`. Ele desliga a senha
(`PasswordAuthentication`, `KbdInteractiveAuthentication`), aceita só chave
(`AuthenticationMethods publickey`) e não deixa o root entrar com senha. Antes de instalar,
confirme numa **segunda sessão** que a sua chave entra:

```bash
sudo install -m 0644 deploy/ssh/derust.conf /etc/ssh/sshd_config.d/derust.conf
sudo sshd -t && sudo systemctl reload ssh
```

## Isolamento das units

As units que ficam no ar (`w2-dbsrv`, `w2-tmsrv`, `w2-w2gm` e `w2-ws-bridge`) têm o mesmo isolamento,
a lista `HARDENING` de `tools/linux_deploy.py`:
- **usuário sem privilégios** (`User=`), sem nenhuma capability (`CapabilityBoundingSet=`) e sem
  como ganhar privilégio (`NoNewPrivileges`, `RestrictSUIDSGID`);
- **disco só para leitura** (`ProtectSystem=strict`, `ProtectHome=read-only`). Cada unit grava só
  no que precisa (`ReadWritePaths=`):
  - DBSrv: o `DBSRV/Run` (`w2db_pending`, logs, `control.fifo`), o `Common` (`Import*`,
    `Error` e a página de status) e a pasta das métricas;
  - TMSrv: o `TMSRV/Run`, o `Common` e as métricas;
  - w2gm e ws-bridge: nada;
- **`/tmp` e `/dev` próprios**, kernel, cgroups, relógio e hostname protegidos, e os processos
  dos outros usuários escondidos em `/proc` (`ProtectProc=invisible`);
- **rede:** só sockets IPv4, IPv6 e Unix (`RestrictAddressFamilies=`). O DBSrv e o w2db não
  precisam de netlink: o `getaddrinfo` funciona sem ele;
- **chamadas de sistema:** as de um serviço comum (`@system-service`), menos as privilegiadas e as
  de recursos (`~@privileged @resources`), só na arquitetura nativa. A memória não pode ser
  gravável e executável ao mesmo tempo (`MemoryDenyWriteExecute`). Uma chamada fora do filtro
  devolve `EPERM` (`SystemCallErrorNumber=`) em vez de matar o servidor.

O `systemd-analyze security` dá 1.3 ("OK") às quatro, e o CI falha se alguma passar de 2.0.
Para ver na VPS: `systemd-analyze security w2-tmsrv`.

## Testes

- **Rust** (`services/w2db/tests/ops.rs`): o `/metrics`, os relatos num webhook falso (inclusive
  com o webhook fora do ar) e o `w2db check`, que tem de achar dois problemas plantados.
- **C++** (`tests/w2pp_common_tests.cpp`): o formato exato do arquivo `.prom` e a troca atômica.
- **Smoke** (`tools/server_boot_smoke.py`):
  - o passo 17 do LoginClient: `/bug` sem texto, com texto e logo em seguida;
  - o relato nos logs; com `--w2db`, no banco e no webhook falso, escapado;
  - os dois `.prom` e os contadores que o jogo move;
  - o `/metrics` do w2db (a duplicação forçada contada);
  - o `w2db check` no fim.
- **Job `ops` do CI** (Debian 13):
  - `tools/ops_check.py`: toda métrica das regras e do painel existe no código, mais o
    `promtool check config`, o `promtool test rules`, o `amtool check-config` e o
    `caddy validate` do Caddyfile do painel de GM;
  - `tools/w2db_restore.py selftest`, de ponta a ponta com o pgBackRest num repositório local:
    contas sintéticas, backup completo e diferencial, restauração até um instante (o que veio
    depois dele não está lá), restauração até o fim, `w2db check` nas duas, e o arquivamento
    visto no `/metrics`;
  - `systemd-analyze verify` em todas as units geradas, e o `systemd-analyze security` da
    `w2-w2gm` até 2.0;
  - o `sshd -t` com o `deploy/ssh/derust.conf`, e o `sshd -T` confere que senha e
    keyboard-interactive estão desligados.
- **Isolamento das units** (`tools/server_boot_smoke.py --sandbox`): DBSrv, TMSrv e w2db rodam
  cada um numa unit transitória (`systemd-run`) com as propriedades de `HARDENING` e só a árvore do
  teste gravável:
  - no job `mingw-check`, o teste com o w2db, o LoginClient e a duplicação forçada, pelo
    gerenciador do sistema (`--sandbox system`);
  - no job `linux-native`, o build Release da hospedagem, sem o login;
  - fora do CI, `--sandbox user` usa o gerenciador do usuário, sem sudo (com `PrivateUsers=`).
  O job `linux-native` também confere o `systemd-analyze security` das units dos servidores e do
  w2db, até 2.0.
- **Firewall** (`tools/firewall_check.py`, no job `linux-native`): num namespace de rede próprio,
  com um segundo namespace "de fora" ligado por veth, em IPv4 e IPv6:
  - de fora, só 22, 80, 443 e 8281 conectam, e as dez portas locais não;
  - por dentro, todas conectam;
  - uma rajada na 8281 e na 22 passa do limite por IP, e parte dela cai;
  - carregar as regras duas vezes deixa uma tabela só.
  Roda sem root (`unshare -rn`): `python3 tools/firewall_check.py`.
