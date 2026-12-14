# w2db: camada de persistência em PostgreSQL

O `w2db` (`services/w2db`, Rust `#![forbid(unsafe_code)]`) é a biblioteca de persistência em PostgreSQL embutida diretamente no `DBSrv` (e usada pelo `w2gm`), acompanhada de um binário CLI para operação (`migrate`, `check`, `import`, `export`, `invite`, `metrics`, `recover-pending`, `prune`). Sem `DATABASE_URL` nem `w2db.txt`, o `DBSrv` continua nos arquivos legados (`./account`, `./char`) para smoke tests e testes unitários.

## Peças

| Arquivo | O que é |
|---|---|
| `migrations/0001_init.sql` | Esquema consolidado (sqlx): contas, personagens, itens, histórico, versões, guildas, `world_config`, convites, `/bug` e painel de GM |
| `src/model.rs` | Modelo de domínio em Rust puro (`Account`, `Character`, `StoredItem`, `PendingAccountFile`) compartilhando os tipos de `dbsrv-core` (sem gRPC/protobuf) |
| `src/store.rs` | Leitura e gravação incremental de contas/itens (lock determinístico `ORDER BY serial FOR UPDATE`, retry automático em deadlock `40P01`), estado de mundo (`guilds`, `world_config`, ranking), `prune` e `recover-pending` |
| `src/auth.rs` | argon2id, bloqueio por senha errada e códigos de convite |
| `src/legacy.rs` | Codec binário `STRUCT_ACCOUNTFILE` (`8640` bytes) delegando para `dbsrv-core::protocol::account_codec` (usado no `import`/`export`) |
| `src/transfer.rs` | `w2db import`, `w2db export` e `w2db recover-pending` |
| `src/metrics.rs` | Exposição Prometheus (`/metrics`, servido localmente pelo `DBSrv` em `127.0.0.1:9730` e pelo `w2gm` em `127.0.0.1:8730`) |
| `src/discord.rs` | Worker que publica a fila de relatos do `/bug` no Discord (executado dentro do `w2gm`) |
| `src/check.rs` | `w2db check`, conferências de integridade do banco após restauração ou manutenção |
| `src/admin.rs` | Operações do painel de GM e do bot (`services/w2gm`, `docs/GM.md`): sessões do DBSrv, bloqueio, busca, histórico de item, rollback de personagem, convites, cadastro pelo link e contas de GM |

## Comandos CLI

```bash
cd services
SQLX_OFFLINE=true cargo build --release -p w2db
export DATABASE_URL=postgres://w2@localhost/w2db
target/release/w2db migrate
target/release/w2db import /srv/derust/DBSRV/Run      # lê account/<letra>/<CONTA>
target/release/w2db export /tmp/saida [--account NOME]
target/release/w2db invite <id do Discord>            # imprime o código
target/release/w2db check                             # só lê; sai com 1 se achar problema
target/release/w2db metrics                           # imprime métricas de DB/WAL em formato Prometheus
target/release/w2db recover-pending ./w2db_pending [--dry-run] [--force-version] [--remove]
target/release/w2db prune [--days 7]                  # remove órfãos (container=0) antigos e registros expirados
```

Não existe daemon `w2-w2db.service` nem Unix socket gRPC: o `DBSrv` conecta diretamente ao PostgreSQL via `PgPool` (configurado por `DATABASE_URL` em `/etc/derust/dbsrv.env` ou `w2db.txt`), aplica as migrações no boot e expõe `/metrics` em `W2DB_METRICS_ADDR` (padrão `127.0.0.1:9730`). As métricas, os relatos do `/bug` no Discord (no `w2gm`), o `check` e o backup estão em `docs/OPS.md`.

## Esquema

| Tabela | Conteúdo |
|---|---|
| `accounts` | Nome, hashes da senha e da senha numérica, `cargo_coin`, `donate`, `temp_key`, `version`, bloqueio por senha errada, id do Discord, `online_since` e bloqueio de GM |
| `characters` | Uma linha por personagem. Colunas indexadas: classe, `class_master`, nível, exp, gold, guilda e posição (índice de ranking para hidratar `GrindRanking` no boot). O resto vai em `data` (`jsonb`) |
| `items` | Uma linha por item, com o `serial` como chave e constraints de bounds/auto-contestação (`contested_from <> account_id`). Guarda conta, personagem, `container` (0 sem lugar, 1 equipamento, 2 inventário, 3 baú), vaga, índice e os 3 pares efeito/valor |
| `item_events` | Histórico permanente de cada serial: `create`, `import`, `move`, `transfer`, `contest`, `remove`, `destroy`, `dupe_suspect`, `restore` e `delete_character` |
| `account_versions` | Últimas 20 versões de cada conta (snapshot JSONB gerado em memória durante o save), para rollback sem restaurar o banco |
| `guilds` | Estado persistido das guildas (`fame`, `clan`, `citizen`, `sub1..3`, `ally_guild`, `war_guild`) gravado write-through pelo `DBSrv` |
| `world_config` | Configuração global por `server_index` (`sapphire`, `last_capsule`) gravada write-through pelo `DBSrv` |
| `invites`, `bug_reports` | Convites de uso único (com quem criou e cancelamento) e relatos do `/bug` |
| `registrations` | Links do `/registrar`: sha256 do token, convite e validade |
| `gm_users`, `gm_sessions`, `gm_audit` | Contas de GM (argon2id e TOTP), sessões do painel (sha256 do token) e registro de auditoria |

Em `accounts`, `online_since` marca a conta carregada no `DBSrv`, e `banned_until` / `ban_reason` são o bloqueio pelo GM (`docs/GM.md`). A gravação da conta não mexe nessas três colunas.

Os dados pessoais de `STRUCT_ACCOUNTINFO` não entram no banco: nome real, SSN, e-mail, telefone e endereço.

Os nomes de conta e de personagem são únicos sem diferença de maiúsculas (`W2StrUpper`, ASCII). No banco os textos ficam em UTF-8, convertidos de/para CP1252 com mapeamento exato dos 5 bytes indefinidos para controles C1.

## Gravação incremental e concorrência

A unidade de gravação é a conta inteira, dentro de uma transação com a linha da conta travada (`FOR UPDATE`) e retry automático em caso de deadlock (`40P01`):

1. A versão enviada tem que bater com a do banco; senão retorna conflito de versão (`VersionConflict`) sem gravar nada.
2. Apenas personagens realmente alterados são atualizados (`diff` contra o estado atual no banco). Um personagem só some com `delete_character`.
3. `place_items` lê apenas os itens ativos da conta (`container <> 0`) + os seriais estrangeiros/órfãos pedidos, trava todos os seriais envolvidos em ordem determinística (`ORDER BY serial FOR UPDATE`), estaciona (`container = 0`) apenas os itens removidos ou que mudam de vaga, e aplica `UPDATE` somente nos itens que mudaram:
   - **serial 0:** item novo. Ganha serial (`create`) e retorna em `assigned`.
   - **serial desta conta:** move se mudou de vaga (`move`); se nada mudou, zero escrita.
   - **serial de outra conta, lá sem lugar (`container = 0`):** muda de dono (`transfer`).
   - **serial numa vaga viva de outra conta:** muda de dono (`contest`) e marca `contested_from` atomicamente na mesma query. A marca sai quando a conta marcada grava sem o serial.
   - **serial disputado mantido pela conta original, repetido ou inexistente:** suspeita de duplicação (`dupe_suspect`, ganha serial novo e registra o `original_serial`).
   - **serial desta conta ausente na gravação:** fica sem lugar (`remove`), aguardando `transfer` ou poda periódica (`prune`, após 7 dias, preservando `item_events`).
   - **serial em `destroyed`:** apagado (`destroy`).
4. A versão sobe e o snapshot JSONB vai para `account_versions` (montado em memória sem nova consulta ao banco), mantendo as últimas 20 versões.

## Login

- Senhas e senhas numéricas são guardadas em argon2id (m = 19 MiB, t = 2, p = 1), rodando em `spawn_blocking` fora das threads do Tokio.
- 5 erros seguidos bloqueiam a conta por 15 minutos (`Locked`).
- Conta inexistente também gasta tempo de hash (proteção contra enumeração).
- Conta bloqueada pelo GM (`banned_until` no futuro): senha certa responde `Banned`; senha errada continua `WrongPassword`.

## No DBSrv

O `DBSrv` (`services/dbsrv`) embute o crate `w2db` via `PgStore` + `AccountExecutor`:

- **Ativação:** `DATABASE_URL` no ambiente (produção: `/etc/derust/dbsrv.env`) ou a primeira linha de `w2db.txt`. Se configurado e o Postgres estiver inacessível, o `DBSrv` falha no boot em vez de cair silenciosamente para flat-files.
- **Concorrência por conta:** logins (Argon2id), `ACCOUNT_SECURE`, `DB_SAVE_MOB`, `SAVING_QUIT`, `DB_NO_NEED_SAVE`, criação/remoção/arch de personagem, `DB_SERVER_CHANGE`, `/bug` e `ImportUser`/`UpdateUser` executam em workers assíncronos por conta (FIFO estrito por conta, paralelos entre contas distintas), nunca bloqueando o event loop principal nem outros jogadores.
- **Encerramento limpo (`SIGTERM`/`SIGINT`):** para de aceitar conexões, drena eventos em fila e aguarda todos os saves/logouts em voo terminarem (timeout de 45 s) antes de zerar sessões (`reset_sessions`).
- **Estado de mundo:** no boot carrega `world_config`, `guilds` e o top-500 de `characters` (`GrindRanking`), e persiste alterações de safira/guildas/aliança/guerra em write-through.
- **Manutenção automática:** a cada 6 horas roda `prune_maintenance` para remover itens órfãos (`container = 0`) com mais de 7 dias e links `registrations` expirados.
- **Fallback resiliente (`w2db_pending`):** em erros transitórios de banco faz retry curto com backoff; se ainda falhar, grava `./w2db_pending/<CONTA>.json` de forma atômica (`tmp` + `rename`) **sem senha nem senha numérica em texto claro** (`PendingAccountFile`), recuperável depois com `w2db recover-pending ./w2db_pending --remove` (preservando hashes de senha/numérica, `discord_id`, bloqueio e seriais).

### Seriais

Os seriais ativos ficam no `SerialCoordinator` do `PgStore` (protegido por mutex de curta duração, nunca mantido através de `.await`), mantendo a mesma dedução determinística e suporte a `STRUCT_ITEMHANDOFF` nas trocas entre contas.

### O que ainda não passa pelo w2db

- **Cápsulas (`0x0C3C..0x0C3E`):** reservado para etapa futura.
- **DayLog em arquivo:** permanece como log local do `DBSrv`.

## Testes

Precisam de um Postgres 17 (o `sqlx::test` cria um banco isolado por teste):

```bash
cd services
export DATABASE_URL=postgres://w2@localhost/w2db
cargo test
SQLX_OFFLINE=true cargo clippy --all-targets -- -D warnings
cargo sqlx prepare --workspace --check -- --all-targets
```

- **`services/w2db/tests/roundtrip.rs`:** arquivos sintéticos e contas aleatórias passam pelo banco e exportação voltando idênticos (sem PII).
- **`services/w2db/tests/store.rs`:** login, bloqueio, numérica, diff incremental, trocas concorrentes sem deadlock (`40P01`), suspeita de duplicação, `guilds`/`world_config`/ranking, `prune` e `recover-pending`.
- **`services/w2db/tests/admin.rs`:** sessões, bloqueio, rollback de personagem, convites, cadastro e busca.
- **`services/w2db/tests/ops.rs`:** `/metrics`, webhook `/bug` e `w2db check`.
- **`services/dbsrv/tests/pg_store_tests.rs`:** `PgStore`, `AccountExecutor` concorrente, isolamento de criação falha, `w2db_pending/*.json` sem segredos + recovery, estado de mundo e drain no shutdown.
- **Smoke E2E:** `python3 tools/server_boot_smoke.py <bin_dir> --require-login --w2db services/target/debug/w2db --w2gm services/target/debug/w2gm --forced-dupe --sandbox system`.
