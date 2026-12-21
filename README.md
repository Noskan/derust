# derust

> [!WARNING]
> **Projeto desativado e arquivado em 21/12/2026.**
> Os servidores de produção, o cliente Web público, o bot do Discord, os backups e os workflows agendados de CI foram desligados. Este repositório permanece arquivado apenas como referência histórica.

Monorepo unificando o servidor (**W2PP**) e o cliente (**TMProject**) do *With Your Destiny (WYD)*, preservando o histórico completo de commits de ambos os repositórios originais.

## Estrutura do Projeto

- `services/` — Servidores, ponte Web, suítes de teste e utilitários em Rust (`#![forbid(unsafe_code)]` em `dbsrv*`, `tmsrv*`, `ws-bridge`, `tmclient-*`, `loadbot`, `tmfuzz` e `tmscenario`):
  - `services/dbsrv-core/` + `services/dbsrv/` (`DBSrv`) — Servidor de banco de dados em Rust (PostgreSQL direto via crate `w2db` com filas FIFO concorrentes por conta, fallback atômico `w2db_pending/*.json`, flat-file legado e métricas Prometheus em `:9730`).
  - `services/tmsrv-core/` + `services/tmsrv/` (`TMSrv`) — Game server completo em Rust (26 slices migrados + daemon assíncrono).
  - `services/ws-bridge/` (`ws-bridge`) — Ponte HTTP + WebSocket em Safe Rust servindo o cliente Web (`web/`, `TMProject.{js,wasm}`, `core.pack` gzip, Range 206, ETag, proteção anti-DoS e `/metrics` Prometheus) sobre o `TMSrv` interno.
  - `services/tmclient-*` + `services/tmclient-ffi/` — Núcleo do cliente em Safe Rust (11 crates compilados como staticlib para `wasm32-unknown-emscripten` e `x86_64-unknown-linux-gnu`).
  - `services/tmscenario/` (`tmscenario`) — 82 cenários funcionais + 9 varreduras de dados (~27.350 casos) contra o `TMSrv` de produção em Rust (`coverage_map.py` mede cobertura `llvm-cov` de 60/60 handlers).
  - `services/loadbot/` (`loadbot`) — Bots de carga da B4 em Rust seguro (`selftest`, `plan`, `prepare`, `run` via `tools/load_bots.py`).
  - `services/tmfuzz/` (`tmfuzz`) — Fuzzing em Rust seguro do `PacketFramer` e do `TmWorld` real (`tools/fuzz_tmsrv.py`).
  - `services/w2db/` (`w2db`) — Biblioteca de persistência PostgreSQL embutida no `DBSrv`/`w2gm` + CLI operacional (`migrate`, `check`, `import`, `export`, `invite`, `metrics`, `recover-pending`, `prune`). Ver [`docs/W2DB.md`](docs/W2DB.md).
  - `services/w2gm/` (`w2gm`) — Painel web de GM, bot Discord e worker de relatos `/bug` (com `/metrics` em `:8730`). Ver [`docs/GM.md`](docs/GM.md).
- `shared/protocol/` (`w2_shared`) — Cabeçalhos compartilhados (`GameStructs.h`, `Opcodes.h`, `ItemEffect.h`, `Language.h` e `account_layout.txt`).
- `web/` — Shell Web oficial (`index.html`, `shell.js`, `sw.js`) em `1440×1080` (4:3) com cache OPFS de `core.pack`, armazenamento persistente (`navigator.storage.persist()`), cache `/assets/*` versionado via `assetsTag`, WebGPU e áudio Web Audio API.
- [`client/`](client/README.md) — Cliente oficial WebAssembly/WebGPU (e alvo nativo Linux WebGPU/NULL para dev e smoke headless), organizado em:
  - `client/src/` (`TMProject`) — `core/`, `common/`, `net/`, `crypto/` (`tm_crypto`), `render/`, `audio/`, `ui/`, `scene/`, `world/`, `entities/`, `skills/`, `effects/`, `gameplay/`, `resources/` e camada de plataforma `platform/` (`d3d9_wgpu/`, `sdl_host.cpp`, `vfs.cpp`, `audio_sdl.cpp`, `net_transport.cpp`).
  - `client/docs/` — Documentação auxiliar do cliente.
- [`docs/WEBGPU_BROWSER_PORT.md`](docs/WEBGPU_BROWSER_PORT.md) — Guia de build, execução local e deploy em produção do cliente Web oficial (WASM + WebGPU + `ws-bridge` + Caddy + nftables + Prometheus).
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — Mapa completo de módulos, diagrama de dependências, travas de ABI e regras de fronteira.
- [`docs/OPS.md`](docs/OPS.md) — Operação do servidor no ar: backup e restauração (pgBackRest), métricas, alertas no Discord e o `/bug`.
- [`docs/GM.md`](docs/GM.md) — Painel de GM, bot do Discord (`/convite`, `/registrar`) e cadastro pelo link de uso único.
- [`docs/DADOS_GLOBAL.md`](docs/DADOS_GLOBAL.md) — Dados do WYD Global no cliente: modelo híbrido, formatos lidos direto e a camada gerada por [`tools/global_client_data.py`](tools/global_client_data.py).
- [`docs/TESTES.md`](docs/TESTES.md) — Plano de testes do jogo todo com os dados reais: harness de cenários, varredura dos dados, recusas na produção e bots de carga.
- [`tools/check_boundaries.py`](tools/check_boundaries.py) — Verificador automático de fronteiras de dependência entre módulos.
- [`tests/`](tests/CMakeLists.txt) — Suíte de caracterização CTest nativa no Linux (`tmproject_characterization_tests`) e `LoginClient` nativo para o smoke de login.

## Build do cliente Web (Emscripten WASM + WebGPU)

O cliente oficial roda no navegador desktop via WebAssembly + WebGPU (o legado Win32/D3D9/Launcher está arquivado na tag `archive/win32-d3d9`). Detalhes completos em [`docs/WEBGPU_BROWSER_PORT.md`](docs/WEBGPU_BROWSER_PORT.md).

```bash
# 1. Cliente WASM + WebGPU (requer emsdk + target wasm32-unknown-emscripten)
source ~/.local/emsdk/emsdk_env.sh
emcmake cmake -S . -B build/wasm-webgpu -G Ninja -DCMAKE_BUILD_TYPE=Release -DTM_BACKEND=WEBGPU -DDERUST_BUILD_TESTS=OFF
ninja -C build/wasm-webgpu -j 4

# 2. Ponte HTTP + WebSocket (Safe Rust)
cargo build --manifest-path services/Cargo.toml --locked --release -p ws-bridge -j 4

# 3. Testes de caracterização e LoginClient nativos no Linux (sem Wine/MinGW)
cmake --preset linux-tests
ninja -C build/linux-tests -j 4
ctest --test-dir build/linux-tests --output-on-failure
```

## Build (Linux x86_64, servidores)

Os servidores de produção (`DBSrv`, `TMSrv`, `w2db`, `w2gm`, `ws-bridge`) rodam em Rust no Linux. Detalhes de operação estão em [`docs/LINUX.md`](docs/LINUX.md) e [`docs/WEBGPU_BROWSER_PORT.md`](docs/WEBGPU_BROWSER_PORT.md).

```bash
# Servidores de produção e ponte Web (Rust)
cargo build --manifest-path services/Cargo.toml --locked --release -p dbsrv --bin DBSrv -p tmsrv --bin TMSrv -p w2db -p ws-bridge
cargo test --manifest-path services/Cargo.toml --locked
python3 tools/linux_deploy.py /srv/w2 \
  --dbsrv services/target/release/DBSrv \
  --tmsrv services/target/release/TMSrv \
  --w2db services/target/release/w2db \
  --ws-bridge services/target/release/ws-bridge \
  --web-dir web --wasm-dist build/wasm-webgpu/client
```

Dados do jogo: [`tools/w2_bin_csv.py`](tools/w2_bin_csv.py) converte os `.bin` do cliente nos `.csv` que o servidor lê. Depois de escrever o csv, o script o relê imitando o leitor do servidor e lista campo a campo o que o servidor leria diferente do binário (por exemplo um nome com espaço, um efeito sem nome no `ItemEffect.h` ou o `ForceDamage` da skill, que o csv não tem). O teste de jogo confere essa imitação contra o `ItemList.bin` que o próprio servidor grava. Também aceita os arquivos do WYD Global atual (itens de 172 bytes, skills de 104), detectados pelo tamanho, e os leva ao layout do servidor com um resumo do que não cabe.

```bash
python3 tools/w2_bin_csv.py itemlist <cliente>/ItemList.bin -o Common/itemlist.csv   # aplica o ExtraItem.bin ao lado
python3 tools/w2_bin_csv.py skilldata <cliente>/SkillData.bin -o Common/SkillData.csv
```

Para verificar localmente as fronteiras de `#include`:

```bash
python3 tools/check_boundaries.py
```

Teste de partida (servidores Rust + `LoginClient` nativo Linux, sem Wine/MinGW):

```bash
mkdir -p build/bin && cp services/target/release/DBSrv services/target/release/TMSrv build/linux-tests/tests/LoginClient build/bin/
python3 tools/server_boot_smoke.py build/bin --require-login
```

Testes (Cargo e CTest nativos no Linux):
- `cargo test --manifest-path services/Cargo.toml --locked`: suítes unitárias, de caracterização (`services/tmsrv-core/tests/characterization_tests.rs`), layout binário (`shared/protocol/account_layout.txt` em `dbsrv-core` e `w2db`), propriedades (`proptest`) e E2E dos servidores Rust.
- [`tmproject_characterization_tests`](tests/tmproject_characterization_tests.cpp): hashes de referência para ~55 funções `BASE_*` do cliente (`client/src/common`), com as tabelas lidas pelos leitores do cliente na camada do `global_client_data.py`. Regrave com `tmproject_characterization_tests <camada> <data/global> <árvore> --print`.
- Cenários do TMSrv ([`tmscenario`](services/tmscenario)): 82 cenários funcionais do TMSrv de produção em Rust (`tmsrv::world::TmWorld`) no mundo real (contas, combate, itens, composição, troca, social, mundo, sistemas e recusas), com relógio virtual e sorteio fixo, conferindo os pacotes que o cliente recebe; `cargo run --release --manifest-path services/Cargo.toml -p tmscenario -- <árvore> [filtro] [-v]`. O [`coverage_map.py`](tools/coverage_map.py) mede com `RUSTFLAGS="-C instrument-coverage"` e `llvm-cov` os 60 handlers alcançados por grupo (`python3 tools/coverage_map.py <tmscenario> --tree <árvore>`).
- Varredura dos dados ([`tmscenario`](services/tmscenario)): `cargo run --release --manifest-path services/Cargo.toml -p tmscenario -- <árvore> --sweep --known services/tmscenario/known_failures.txt` confere cada loja, quest, monstro, nível, skill, item, receita, taxa de refino e ponto do mapa de `data/` contra o TMSrv de produção em Rust (`tmsrv::world::TmWorld`); caso novo que falha reprova, e o [`sweep.yml`](.github/workflows/sweep.yml) roda em cada push/PR e todo dia.
- [`data_lint.py`](tools/data_lint.py): a coerência dos dados na saída dos geradores (itens usados que não existem, nomes do NPCGener sem arquivo, mensagens do Language.txt, ItemList do cliente e do servidor, formatos da camada). Roda no CI e no fim do `global_server_data.py build`; as falhas conhecidas ficam em `tools/data_lint_known.txt`.
- [`server_boot_smoke.py`](tools/server_boot_smoke.py): sobe o DBSrv e o TMSrv do build Linux com a árvore real, montada de `data/` como no deploy (só o `DropItem` muda); no CI, o build com AddressSanitizer e UBSan. Confere que o TMSrv conecta no DBSrv, que as portas 7514/8895/8281 aceitam conexão e que os dois seguem no ar sem MessageBox nem exceção. Com o `LoginClient` nativo ([`tools/login_client`](tools/login_client/LoginClient.cpp), montado com o `CPSock` e as structs do cliente) no mesmo diretório, faz também o login e uma sessão curta de jogo de ponta a ponta: cria duas contas pelo `ImportUser` do DBSrv, entra, define a senha numérica, cria e apaga personagens e entra no jogo com os dois; depois confere que um vê o outro, chat, movimento (inclusive para uma casa ocupada), soltar e pegar item, troca de posição, uso de poção, a volta do personagem com o inventário gravado, o abate de um Porco do Campo de Treino com a EXP e a troca entre os dois jogadores, cada resposta no layout do cliente (o CI exige isso com `--require-login`). Não cobre lojas nem as falas dos NPCs.

Bugs latentes do código legado encontrados por essas ferramentas, os mantidos por paridade e os já corrigidos (cada um com teste): [`docs/BUGS_LATENTES.md`](docs/BUGS_LATENTES.md).

## Status da Modularização

- **Fase 1 (concluída)**: Reorganização modular via `git mv`, migração para CMake + presets Win32, pipeline CI no GitHub Actions (`windows-latest` Debug/Release), verificador de fronteiras e travas de ABI em `ProtocolLayoutCheck.cpp`.
- **Fase 2 — Onda 1 (concluída)**: Limpeza de `ItemEffect.h` para PT-BR, `.clang-format`, documentação Doxygen/inline em PT-BR e fatiamento dos 4 maiores *god-files*: `server/common/Basedef.cpp` (`Basedef`/`BaseItem`/`BaseCombat`), `tmsrv/core/Server.cpp` (5 sistemas em `tmsrv/systems/`), `TMFieldScene.cpp` (5 TUs) e `TMHuman.cpp` (5 TUs).
- **Fase 2 — Onda 2 (concluída)**: Fatiamento de `_MSG_UseItem.cpp` (5 sub-handlers), `_MSG_Quest.cpp` (3 sub-handlers), `MobKilled.cpp` (Exp/Drops/PvP), `CFileDB.cpp` (pacotes de conta e mundo), `SGrid.cpp` (4 TUs) e `TMGround.cpp` (3 TUs), além da suíte CTest [`w2pp_common_tests`](tests/w2pp_common_tests.cpp) integrada ao CI.
- **Fase 2 — Onda 3 (concluída)**: Fatiamento de `dbsrv/core/Server.cpp` (Admin/Config/Logs), `ProcessSecMinTimer.cpp` (`ScheduledEventSystem` e `MobAISystem` em `tmsrv/systems/`), `RenderDevice.cpp` (Shaders/Rect/Geom), `client/src/common/Basedef.cpp` (`BaseItem`/`BaseCombat`/`BaseWorld`), `SControl.cpp` (Text/Buttons/List) e `TMScene.cpp` (Resources/Packets/Ground).
- **Fase 2 — Onda 4 (concluída)**: Segunda passada isolando funções gigantes em TUs próprias: `tmsrv/core/Server.cpp` (Window/Config/Logs), `server/common/BaseLoaders.cpp`, `TMFieldScene_*` (Panels/HUD/MsgBox/PacketAttack/PacketItems/Init/FrameMove/AutoSkill/Items) e `TMHuman_*` (FrameMove/Render).
- **Fase 3 (concluída)**: Job de CI `mingw-check` (cross-compile mingw + testes no wine) e remoção das construções exclusivas do MSVC concluídos; decomposição das funções gigantes: 71 handlers de `OnControlEvent` em `TMFieldScene_Controls.cpp`, etapas nomeadas em `FrameMove`, `SkillUse`, `AutoSkillUse` e `OnPacketAttack` (inclusive blocos com retorno antecipado, via `bool Etapa(..., int& nReturnValue)`), a decomposição recursiva das maiores etapas e de `TMHuman::InitObject`/`FrameMove` (59 métodos; ~5.800 para ~2.100 linhas nas seis funções) e, por fim, os blocos acima de 250 linhas: os ramos da cadeia por skill de `PacketAttack_Attacker` viraram métodos, mantendo ordem e condições, e `MobAttack` também foi decomposta. Verificação sem rodar o jogo: testes de caracterização de `BASE_*` conferidos contra a `pre-modularization`, checagem de avisos do GCC com linha de base e tag `pre-phase3-decomposition` para `git bisect`. Ver [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).
- **Alinhamento com o cliente (concluído, salvo os recursos novos)**: o servidor e o cliente vêm de versões diferentes do jogo; o alvo é a versão do cliente. O login já está no layout do cliente (`STRUCT_MOB` de 1024 bytes, pacotes 0x20D/0xFDE/0x20F/0x211/0x213/0x114 e `APP_VERSION` 1758), travado por `static_assert` em `server/common/ProtocolLayoutCheck.cpp` e pelo login de ponta a ponta no CI. Os pacotes de jogo com campos fora do lugar (chat, party, ataque, itens, score) também já seguem o cliente. As regras `BASE_*` em comum (itens, refinação, combate, equipar, troca, rota) também são as do cliente, conferidas entrada a entrada pelo `tools/divergence/base_compare.cpp`. As structs que já são iguais nos dois lados ficam em `shared/protocol/`; a triagem dos pacotes de um lado só está em `docs/PACOTES_DE_UM_LADO.md`. O mapa do que difere (pacotes casados por opcode, structs medidas pelo compilador e regras `BASE_*` rodadas com as mesmas entradas nos dois lados) está em [`docs/DIVERGENCIAS.md`](docs/DIVERGENCIAS.md), gerado por `python3 tools/divergence_map.py`. Ficam fora por ora a troca de servidor (0x52A) e os recursos que só o cliente tem (quiz, jackpot, loja de cash e outros), que seriam regras de jogo novas no servidor.

## Histórico e Licença

- O histórico completo de commits foi preservado via `git mv` (use `git log --follow -- <arquivo>`).
- Ambos os projetos originais são licenciados sob **GNU GPL v3** (veja [`LICENSE`](LICENSE)).
