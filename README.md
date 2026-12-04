# derust

Monorepo unificando o servidor (**W2PP**) e o cliente (**TMProject**) do *With Your Destiny (WYD)*, preservando o histórico completo de commits de ambos os repositórios originais.

## Estrutura do Projeto

- `services/` — Servidores e utilitários em Rust (`#![forbid(unsafe_code)]` em `dbsrv*`, `tmsrv*`, `loadbot` e `tmfuzz`):
  - `services/dbsrv-core/` + `services/dbsrv/` (`DBSrv`) — Servidor de banco de dados em Rust (gRPC para `w2db`, flat-file legado e métricas Prometheus).
  - `services/tmsrv-core/` + `services/tmsrv/` (`TMSrv`) — Game server completo em Rust (26 slices migrados + daemon assíncrono).
  - `services/loadbot/` (`loadbot`) — Bots de carga da B4 em Rust seguro (`selftest`, `plan`, `prepare`, `run` via `tools/load_bots.py`).
  - `services/tmfuzz/` (`tmfuzz`) — Fuzzing em Rust seguro do `PacketFramer` e do `TmWorld` real (`tools/fuzz_tmsrv.py`).
  - `services/w2db/` (`w2db`) — Serviço de persistência PostgreSQL via gRPC em Unix socket. Ver [`docs/W2DB.md`](docs/W2DB.md).
  - `services/w2gm/` (`w2gm`) — Painel web de GM e bot Discord. Ver [`docs/GM.md`](docs/GM.md).
  - `services/launcher/` (`Launcher.exe`) — Atualizador Win32 do cliente. Ver [`docs/LAUNCHER.md`](docs/LAUNCHER.md).
- [`server/`](server/README.md) — Bibliotecas C++ legadas (`server/common/`, `server/tmsrv/` como `tmsrv_core`) mantidas temporariamente no Linux apenas para o harness de cenários (`tests/scenario`); não gera mais executáveis de servidor (`server/dbsrv/`, `TMSrv` C++, `tests/loadbot/` e `tests/fuzz/` C++ já foram descomissionados).
- `shared/protocol/` (`w2_shared`) — Cabeçalhos compartilhados (`GameStructs.h`, `Opcodes.h`, `ItemEffect.h`, `Language.h` e `account_layout.txt`).
- [`client/`](client/README.md) — Cliente C++ DirectX 9 importado de [Noskan/tm-project](https://github.com/Noskan/tm-project), organizado em:
  - `client/src/` (`TMProject`) — `core/`, `common/`, `net/`, `crypto/` (`tm_crypto`), `render/`, `audio/`, `ui/`, `scene/`, `world/`, `entities/`, `skills/`, `effects/`, `gameplay/` e `resources/`.
  - `client/patch/` (`ClientPatch_v7662`) — DLL opcional de patch para cliente v7662 (`-DW2PP_BUILD_CLIENT_PATCH=ON`).
  - `client/third_party/directx/` (`tm_directx`) — Headers e bibliotecas do DirectX 9 SDK.
  - `client/docs/` — Documentação auxiliar do cliente.
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — Mapa completo de módulos, diagrama de dependências, travas de ABI, regras de fronteira e roteiro da Fase 2.
- [`docs/OPS.md`](docs/OPS.md) — Operação do servidor no ar: backup e restauração (pgBackRest), métricas, alertas no Discord e o `/bug`.
- [`docs/GM.md`](docs/GM.md) — Painel de GM, bot do Discord (`/convite`, `/registrar`) e cadastro pelo link de uso único.
- [`docs/DADOS_GLOBAL.md`](docs/DADOS_GLOBAL.md) — Dados do WYD Global no cliente: modelo híbrido, formatos lidos direto e a camada gerada por [`tools/global_client_data.py`](tools/global_client_data.py).
- [`docs/LAUNCHER.md`](docs/LAUNCHER.md) — Launcher do cliente (`services/launcher`): atualização da pasta dos jogadores pelo manifest publicado na VPS, sem reenviar o `.zip`.
- [`docs/TESTES.md`](docs/TESTES.md) — Plano de testes do jogo todo com os dados reais: harness de cenários, varredura dos dados, recusas na produção e bots de carga.
- [`tools/check_boundaries.py`](tools/check_boundaries.py) — Verificador automático de fronteiras de dependência entre módulos.
- [`tests/`](tests/CMakeLists.txt) — Suíte de testes unitários CTest (`w2pp_common_tests`) para funções puras e layout binário do servidor.

## Build do cliente (Windows Win32 / MSVC)

No Windows o build é só o do cliente: `TMProject`, o `ClientPatch_v7662` (com `-DW2PP_BUILD_CLIENT_PATCH=ON`), o `LoginClient` e os testes do cliente. Os servidores são só Linux.

```powershell
# Configurar (Visual Studio 2022 Win32)
cmake --preset win32-msvc

# Ou autodetectando a versão do Visual Studio instalada
cmake -S . -B build/win32-msvc -A Win32

# Compilar Debug ou Release
cmake --build build/win32-msvc --config Debug --parallel
cmake --build build/win32-msvc --config Release --parallel

# Executar testes unitários (CTest)
ctest --test-dir build/win32-msvc -C Debug --output-on-failure
```

## Build (Linux x86_64, servidores)

Os servidores de produção (`DBSrv`, `TMSrv`, `w2db`, `w2gm`) rodam em Rust no Linux; o cliente fica só no Windows. Detalhes de operação estão em [`docs/LINUX.md`](docs/LINUX.md).

```bash
# Servidores de produção (Rust)
cargo build --manifest-path services/Cargo.toml --locked --release -p dbsrv --bin DBSrv -p tmsrv --bin TMSrv -p w2db
python3 tools/linux_deploy.py /srv/w2 --w2db services/target/release/w2db   # árvore da produção e unidades do systemd

# Suíte de testes C++ legados (w2pp_*_tests, account_layout)
python3 tools/linux_warning_check.py --build-dir build/linux   # compila e confere avisos do gcc com a linha de base
ctest --test-dir build/linux --output-on-failure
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

Checagem cruzada do cliente com mingw-w64 i686 no Linux. Ela compila todas as TUs do cliente (`-O2`, ponto flutuante SSE2 como o MSVC), linka o `LoginClient.exe`, roda os testes do cliente no wine e compara os avisos do GCC acompanhados com a linha de base da versão do compilador (`tools/mingw_warning_baseline-gcc<N>.txt`). As TUs que ainda só compilam no MSVC ficam em [`tools/mingw_known_failures.txt`](tools/mingw_known_failures.txt).

```bash
sudo apt install g++-mingw-w64-i686 wine xvfb   # wine32 para os testes e o LoginClient; xvfb para o teste de partida
python3 tools/mingw_check.py --keep build/mingw
# teste de partida: servidores Rust e o LoginClient.exe no mesmo diretório
mkdir -p build/bin && cp services/target/release/DBSrv services/target/release/TMSrv build/mingw/LoginClient.exe build/bin/
python3 tools/server_boot_smoke.py build/bin --require-login
python3 tools/mingw_check.py --update-warning-baseline   # após remover ou justificar avisos
```

Testes (CTest no Linux para os do servidor e no MSVC para o do cliente, que roda também no wine pelo `mingw_check`):
- [`w2pp_common_tests`](tests/w2pp_common_tests.cpp): casos unitários e travas de ABI.
- [`w2pp_characterization_tests`](tests/w2pp_characterization_tests.cpp): hashes de referência de ~40 funções `BASE_*` com as tabelas e os mobs reais (a árvore que o CMake monta de `data/` com o `global_server_data.py`): cada item do ItemList, cada skill e cada mob como entrada. Após uma mudança **intencional** de regra ou dos dados, regrave com `w2pp_characterization_tests <árvore> --print`.
- [`tmproject_characterization_tests`](tests/tmproject_characterization_tests.cpp): o mesmo para ~55 funções `BASE_*` do cliente (`client/src/common`), com as tabelas lidas pelos leitores do cliente na camada do `global_client_data.py`. Regrave com `tmproject_characterization_tests <camada> <data/global> <árvore> --print`.
- Cenários do TMSrv ([`tmscenario`](services/tmscenario)): 82 cenários funcionais do TMSrv de produção em Rust (`tmsrv::world::TmWorld`) no mundo real (contas, combate, itens, composição, troca, social, mundo, sistemas e recusas), com relógio virtual e sorteio fixo, conferindo os pacotes que o cliente recebe; `cargo run --release --manifest-path services/Cargo.toml -p tmscenario -- <árvore> [filtro] [-v]`. O [`coverage_map.py`](tools/coverage_map.py) mede com `RUSTFLAGS="-C instrument-coverage"` e `llvm-cov` os 60 handlers alcançados por grupo (`python3 tools/coverage_map.py <tmscenario> --tree <árvore>`).
- Varredura dos dados ([`tmscenario`](services/tmscenario)): `cargo run --release --manifest-path services/Cargo.toml -p tmscenario -- <árvore> --sweep --known services/tmscenario/known_failures.txt` confere cada loja, quest, monstro, nível, skill, item, receita, taxa de refino e ponto do mapa de `data/` contra o TMSrv de produção em Rust (`tmsrv::world::TmWorld`); caso novo que falha reprova, e o [`sweep.yml`](.github/workflows/sweep.yml) roda em cada push/PR e todo dia.
- [`data_lint.py`](tools/data_lint.py): a coerência dos dados na saída dos geradores (itens usados que não existem, nomes do NPCGener sem arquivo, mensagens do Language.txt, ItemList do cliente e do servidor, formatos da camada). Roda no CI e no fim do `global_server_data.py build`; as falhas conhecidas ficam em `tools/data_lint_known.txt`.
- [`server_boot_smoke.py`](tools/server_boot_smoke.py): sobe o DBSrv e o TMSrv do build Linux com a árvore real, montada de `data/` como no deploy (só o `DropItem` muda); no CI, o build com AddressSanitizer e UBSan. Confere que o TMSrv conecta no DBSrv, que as portas 7514/8895/8281 aceitam conexão e que os dois seguem no ar sem MessageBox nem exceção. Com o `LoginClient.exe` ([`tools/login_client`](tools/login_client/LoginClient.cpp), montado com o `CPSock` e as structs do cliente) no mesmo diretório, faz também o login e uma sessão curta de jogo de ponta a ponta: cria duas contas pelo `ImportUser` do DBSrv, entra, define a senha numérica, cria e apaga personagens e entra no jogo com os dois; depois confere que um vê o outro, chat, movimento (inclusive para uma casa ocupada), soltar e pegar item, troca de posição, uso de poção, a volta do personagem com o inventário gravado, o abate de um Porco do Campo de Treino com a EXP e a troca entre os dois jogadores, cada resposta no layout do cliente (o CI exige isso com `--require-login`). Não cobre lojas nem as falas dos NPCs.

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
