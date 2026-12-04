# Testes do jogo todo

A etapa 2 deixou o loop básico sólido na memória: o TMSrv e o DBSrv rodam com ASan e UBSan, e o
smoke confere login, movimento, itens, combate e abate. As regras do jogo com os dados reais, no
entanto, só foram testadas pelo playtest, e foi lá que apareceram os bugs: loja que não vendia,
NPC de quest que não respondia, monstro com atributo errado, recompensa de nível no índice errado,
compra de skill recusada. Nenhum teste com dados sintéticos pegaria esses bugs, porque eles estão nos
dados ou na regra aplicada aos dados.

Este plano cobre o jogo todo com os dados reais, no CI. A base é o harness do
`tests/fuzz/fuzz_client_message.cpp`, que já roda o TMSrv inteiro dentro do processo de teste.

## Decisões (2026-11-29)

| Tema | Decisão |
|---|---|
| Dados de jogo | Os testes usam os dados reais (distribuição W2PP e WYD Global, PT), versionados em `data/` e no CI. Os dados de jogo sintéticos saem dos testes. Substitui a regra anterior, que só permitia dados sintéticos |
| Dados de jogador | Contas, personagens, logs e o banco da produção nunca entram: são dados dos testadores. As contas dos testes são criadas pelos fluxos de verdade (`ImportUser`, registro pelo convite) |
| Entradas inválidas | Fuzz, pacotes curtos e arquivos corrompidos continuam fabricados, porque testam robustez e não são dados de jogo. As sementes do fuzz passam a sair de sessões com os dados reais |
| Base dos cenários | O harness do `fuzz_client_message`, transformado em biblioteca (T1) |
| Ordem | Dados reais primeiro (B1), depois o harness e a cobertura (B2), a varredura (B3) e os bots (B4) |

## Onde ficam os dados

Decidido em 2026-11-29: `data/` fica no próprio repositório, que continua **público**. A outra
opção era um repositório privado como submódulo, e a terceira, tornar o `derust` privado, o que
traria a cota de minutos do Actions. Os dados ficam no histórico, então trocar de lugar depois não
os despublica.

Origens: a distribuição W2PP em `~/Documentos/Server` e a instalação do WYD Global no prefixo do
wine (`~/.wine-wyd/drive_c/WYD Global`, `ls_version.nfo` 750). A árvore que o
`global_server_data.py` monta a partir delas é igual, byte a byte, à que roda na VPS, menos os
5 NPCs de imposto (Balmus, Bruce, Empis, Judith e Kara), em que o TMSrv grava o imposto acumulado a
cada minuto (`ProcessSecMinTimer.cpp`).

Tamanho: 965 arquivos, 35 MB, dos quais 16 MB são do `HeightMap.dat`. Do cliente entram só as
tabelas que os geradores e os leitores usam. Texturas (`.wyt`), modelos e sons ficam de fora. Sem
Git LFS: cada checkout do CI gastaria a cota de banda do LFS.

## Conteúdo de `data/`

- `data/w2pp/`: da distribuição W2PP, só o que o `tools/global_server_data.py` lê: `BaseMob`,
  `BaseSummon`, `npc/`, `NPCGener.new.txt`, `LevelItem.txt`, `InitItem.csv`, `Language.txt`,
  `gameconfig.txt` e os cinco de `Common/Settings/`. Sem `Admin.txt`, `Mac.txt`, contas,
  guildas nem logs.
- `data/global/`: do Global, só o que os dois geradores leem: `ItemList.bin`, `SkillData.bin`,
  `extraitem.bin`, `HeightMap.dat`, `cdata.bin`, `Env/AttributeMap.dat`, `Env/Field*.trn` e
  `Field*.dat` e os arquivos de `Lang/PT/` com nome ASCII. As tabelas visuais do cliente (listas
  de textura, `MeshList.txt`, `object.bin`, `curse.bin`, `FieldScene2.bin`) entram com a T6.
- `data/MANIFEST`: o sha256 e o tamanho de cada arquivo e a versão do Global. O
  `tools/import_game_data.py import` copia das instalações originais pela lista de permitidos e
  regrava o manifest, mostrando o que entrou, saiu ou mudou. O `check` confere `data/` com o
  manifest, e o `selftest` confere a importação e a lista de permitidos. Arquivo fora da lista não
  entra.
- O `.gitattributes` marca `data/**` como binário: nenhuma plataforma converte fim de linha, e o
  sha256 do manifest vale no checkout do Windows também.

No CI, o `global_server_data.py build` e o `global_client_data.py build` rodam a partir de `data/`.
Os testes rodam na saída deles, que é a mesma árvore que vai para a VPS. Assim, as correções
dos geradores (`NPC_MERCHANT_FIX`, atributos de monstros) também ficam testadas.

## O que muda nos testes de hoje

| Teste | Hoje | Passa a |
|---|---|---|
| `tools/server_boot_smoke.py` | árvore sintética (`BaseMob` e NPCs fabricados por `synthetic_npc_mob`) | a árvore gerada de `data/`; os NPCs do passo 14 viram monstros reais do Campo de Treino |
| `tools/fuzz_tmsrv.py` | árvore sintética | a árvore de `data/`; sementes gravadas de sessões dos cenários |
| `w2pp_characterization_tests`, `tmproject_characterization_tests` | entradas fabricadas | cada item do `ItemList`, cada skill do `SkillData` e os mobs reais como entrada das `BASE_*`; hashes regravados uma vez com o código atual |
| `global_server_data.py selftest`, `global_client_data.py selftest` | origens sintéticas | o build de `data/` conferido contra o manifest |
| `tools/w2_bin_csv.py` | binários sintéticos | o `ItemList.bin` e o `SkillData.bin` reais, ida e volta |
| `tests/data/server_boot` | `gameconfig.txt` de teste | removido |
| `services/w2db` (`roundtrip.rs`) | contas sintéticas | **continua**: conta não é dado de jogo |

## Camadas

### T1 Harness de cenários (`tests/scenario/`)

1. Biblioteca `tmsrv_scenario` a partir do harness do `fuzz_client_message`: o mundo real do
   `tmsrv_core`, o jogador por um socket local e o DBSrv por um socketpair com as respostas
   fabricadas.
2. Captura e decodificação do que o servidor envia, com as structs de `shared/protocol`, e espera
   por tipo com filtro, como o `Wait` do `LoginClient`. Hoje o harness descarta tudo.
3. Relógio virtual. O `CurrentTime` já é controlável; as 47 chamadas de `time()` e `localtime`
   do TMSrv passam por uma função de `common/System`, que o harness controla. Isso cobre os eventos
   por horário, o bilhete do pesadelo e o `g_Hour`.
4. Sorteio. O `W2Rand` (`common/Platform.h`) já é determinístico. O harness fixa a semente por
   cenário e permite repetir uma ação milhares de vezes para medir taxas.
5. Vários jogadores no mesmo mundo, para troca, party, guilda e duelo, e um jogador GM.
6. Montagem de personagem por classe, nível, equipamento e posição, gravada no `STRUCT_MOB`
   que o DBSrv falso entrega.

A gravação pelo DBSrv e pelo w2db continua coberta pelo smoke. O harness testa o TMSrv.

Saída: o abate do passo 14 e cenários de nível, drop e skill rodando no CI com ASan e UBSan, em
segundos.

### T2 Cobertura por funcionalidade

1. Um arquivo de cenários por grupo de handlers (`account`, `combat`, `items`, `combine`,
   `trade`, `social`, `world`) e por sistema (nascimento e IA de monstros, eventos, castelo).
2. Primeiro, as lacunas da etapa 2: subir de nível com o `LevelItem` de cada classe, drop de
   monstro e compra, aprendizado e uso de skill.
3. Regressão dos relatos do `/bug` (tabela abaixo). Daqui em diante, todo bug do playtest
   corrigido leva um cenário no mesmo commit.
4. `tools/coverage_map.py`: quais dos 83 handlers e quais mensagens `_NN_*` os cenários alcançam,
   medido com llvm-cov na rodada dos cenários e publicado no resumo do CI.

Saída: todo handler alcançado por pelo menos um cenário que confere a resposta, não só a
ausência de queda.

### T3 Varredura dos dados

Casos gerados a partir dos dados, um por entrada, com o harness da T1 rodando na árvore de `data/`:

| Varredura | O que confere | Bug do playtest que pegaria |
|---|---|---|
| Lojas | cada NPC com loja lista a loja, e cada item é comprado com gold suficiente | armas do campo de treino |
| NPCs de quest | cada NPC de quest responde na sua faixa de nível; NPC que não é de quest não roda a quest de outro | Coveiro; Loki e Sacerdote Kruno |
| Monstros | um personagem de referência, do nível da área, enfrenta cada monstro do `NPCGener`: dano dado, dano recebido, tempo até o abate, EXP e drop | Tauron dando 1 de dano |
| Níveis | do 1 ao máximo, por classe: EXP da tabela, pontos e `LevelItem` | recompensa por nível |
| Skills | cada skill de cada classe: comprar do mestre, aprender e usar | compra de skill com `TargetID 0` |
| Itens | cada item do `ItemList`: criar e, quando der, equipar, usar e vender | — |
| Combinação e refinação | cada receita dos NPCs de combinação; as taxas do `SancRate` em 10 mil tentativas, dentro da tolerância | Âmago sobrescrevendo o PO |
| Mapa | cada ponto de nascimento, rota, teleporte e cidade cai em casa andável | — |

Para os monstros, a faixa é relativa aos monstros de nível próximo: o caso falha quando o monstro
sai da curva, e não por um número fixo.

Junto vem a checagem estática `tools/data_lint.py`:
- os itens citados em `BaseMob`, `npc/`, `LevelItem`, `InitItem` e `MobMerc` existem no `ItemList`;
- os nomes de `Leader:` e `Follower:` do `NPCGener` existem em `npc/`;
- as mensagens `_NN_*` que o código usa (cerca de 500) existem no `Language.txt`;
- os formatos que o cliente lê conferem: colunas do `QuestSubjects`, `extraitem.bin` com tamanho
  múltiplo do registro;
- o `ItemList` do cliente e o do servidor têm os mesmos itens nos mesmos índices.

A primeira rodada vai achar muita coisa. As falhas aceitas ficam em
`tests/scenario/known_failures.txt`, cada uma com o motivo, como o `mingw_known_failures.txt`.
Falha nova quebra o CI, e a lista só cresce com decisão.

No push roda a checagem estática, mais a varredura dos dados que mudaram. A varredura completa
roda uma vez por dia (workflow agendado) e em toda mudança de `data/` ou dos geradores. Na B3 a
varredura completa saiu em cerca de 2 min com ASan, então ela roda inteira em todo push, em vez da
parte dos dados que mudaram (`.github/workflows/sweep.yml`).

Saída: a varredura completa no CI, com as falhas conhecidas listadas com motivo e nenhuma falha
nova.

### T4 Recusas na produção

Uma métrica `w2_tmsrv_rejects_total{handler,motivo}` em cada ponto onde um handler recusa o
pedido (mensagem de erro ao cliente, saída sem efeito) e um alerta de pico no Alertmanager. O
bug da compra de skill teria aparecido no Grafana antes de alguém reportar.

### T5 Bots de carga

Um bot nativo do Linux, sem wine, com a decodificação de pacotes da T1. De 30 a 100 bots numa
instância de staging (local, ou na VPS em outras portas, nunca no canal dos testadores), com
ASan, por horas: andar, lutar, comprar, trocar e entrar e sair. Os bots vigiam o tick, as
suspeitas de duplicação, as gravações pendentes do w2db e a memória.

Saída: uma rodada longa sem queda nem alerta antes de cada nova leva de testadores.

### T6 Cliente

O cliente é DX9 descompilado e só roda no Windows, então não escala como o servidor:
- os leitores de tabela de `client/src/common` (`BASE_ReadItemList` e os outros) rodam no
  `tmproject_characterization_tests`, no MSVC e no wine, contra a camada gerada de `data/`
  (pegaria o `extraitem.bin` que tirou o rosto dos personagens);
- a lógica que der para separar da tela vira função testável: quebra de linha do chat, listas
  (`SControl_List`) e leitura dos tooltips;
- desenho e estado da interface continuam com o playtest.

## Relatos do `/bug` e a camada de cada um

| # | Relato | Correção | Camada |
|---|---|---|---|
| 1 | personagem sem rosto | `177080c` | T6 (leitor do `ItemList` com a camada) e lint (`extraitem.bin`) |
| 2 | armas do campo de treino não compráveis | `c2d5d84` | T3, lojas |
| 3 | quadrado preto em cima do Carbuncle Wind | aberto | playtest (desenho) |
| 4 | queda no Mestre Grifo na saída do treino | `c2d5d84` | T6 e lint (formato do `QuestSubjects`) |
| 5 | sem o buff do Carbuncle do Coveiro | `c2d5d84` | T2, cenário `world_carbuncle_wind_buffs_bug5` |
| 6, 8 | Coveiro não responde ou não funciona | `c2d5d84` | T3, NPCs de quest |
| 7 | ícone da carta não fecha | `7f8ed9f` | T6, se a lógica sair para função; senão, playtest |
| 9 | recompensa por nível | `7f8ed9f` | T3, níveis |
| 10 | Tauron dá 1 de dano | `7f8ed9f` | T3, monstros |
| 11 | preview da compra de skill | aberto | T6 ou playtest |

## Branches

### B1 `test/real-data`

1. O lugar dos dados (acima) e o `tools/import_game_data.py` com a lista de permitidos e o
   manifest.
2. `data/` preenchido, e os geradores rodando a partir dele no CI.
3. Smoke, fuzz, caracterização, selftests e `w2_bin_csv` nos dados reais (tabela "O que muda").
4. `tools/data_lint.py` no CI e no `global_server_data.py build`, antes do deploy.

Saída: nenhum teste com dado de jogo sintético; o CI verde com os dados reais.

Estado (2026-11-29, CI verde, merge em `a97a7a5`):
- `data/`: 965 arquivos, 35 MB, Global 750; `import_game_data.py check` e `selftest` no CI.
- Teste de partida na árvore real, no build comum e no ASan/UBSan com w2db e duplicação forçada:
  o personagem nasce com o `BaseMob` real (arma de reserva em `Carry[0]`, pilha de 5 poções em
  `Carry[1]`), abate um Porco em 2 ataques (EXP 0 → 86) e troca a arma com o outro jogador. A
  duplicação forçada usa a pilha de poções, que nunca sai de A, e a troca segue conferida à parte.
- Caracterização: 4377 itens, 670 mobs no servidor e 632 no cliente (sem o `BaseSummon`, cujo
  apelido `Dragao_menor` colide no Windows). `World` e `Strings` do servidor não leem tabela e
  ficaram com os hashes da `pre-modularization`; os outros foram regravados.
- `data_lint.py`: nenhuma falha nos dados de hoje (os geradores já corrigem itens, nomes e
  mensagens); o selftest planta uma de cada tipo.
- Fica de fora: o `tools/divergence/base_compare.cpp` (mapa de divergências, fora do CI) ainda dá
  as mesmas tabelas sintéticas aos dois lados, de propósito, para isolar o código.

### B2 `test/scenario-harness`

T1 e T2: o harness, as lacunas da etapa 2, as regressões dos relatos e o mapa de cobertura.

Estado (2026-11-29, conferido localmente; falta o CI):
- Harness: `tests/scenario` (`tmsrv_scenario` e o executor `scenario_tests`, no CTest). O
  executor copia a árvore real para um diretório temporário, carrega o mundo uma vez e roda cada
  cenário num processo filho (`fork`), em paralelo: 73 cenários em cerca de 1 s, e 2,5 s com ASan
  e UBSan. A semente do `W2Rand` vem do nome do cenário. O relógio virtual (`W2Time`,
  `W2ClockSetVirtual`, `W2ClockAdvance` em `common/Platform.h`) trocou as 29 chamadas de `time()`
  do TMSrv e de `server/common`; só as métricas seguem na hora real. O DBSrv falso responde como o
  `CFileDB` (contas, senha numérica, transferência, gravação) e manda o `_MSG_DBSetIndex` da
  partida, como o DBSrv de verdade.
- Cenários: `sc_account`, `sc_combat`, `sc_items`, `sc_combine`, `sc_trade`, `sc_social`,
  `sc_world` e `sc_systems` (nascimento de monstro, monstro agressivo, agenda da guerra de cidades
  e do castelo). Cada um confere a resposta que o cliente recebe, não só a ausência de queda.
- Cobertura (`tools/coverage_map.py`, job `scenario-coverage` do CI): os 60 tipos da tabela de
  despacho do `ProcessClientMessage` (o plano falava em 83 handlers, contando os sub-handlers)
  alcançados, com `--min-handlers 60` como catraca; 14 das 44 respostas do DBSrv e 35 das 225
  mensagens `_NN_*` usadas no código. Por linha: 20% dos handlers, 21% dos sistemas, 48% de `net`.
- Defeitos achados, todos corrigidos ([`BUGS_LATENTES.md`](BUGS_LATENTES.md)): a venda fora das
  cidades, a lista da loja pessoal com 332 bytes da pilha, o log da alma com `Carry[-1]`, o aviso
  das safiras sem o `Parm`, o portão de Noatum de graça para quem não tem reino, a receita do Tiny
  que nunca casava, a Ailyn que cobrava duas vezes, o portão aberto de qualquer distância, o
  `Admin` do GM na conexão errada, o `HomeTownY` da seleção, e o `memset` e o índice além do fim do
  leitor de mensagens.
- Fica para depois: o `fuzz_client_message` ainda tem o harness próprio, e as respostas do DBSrv
  que nenhum cenário pede (guilda, ranking, item do cash) ficam para a B3.

### B3 `test/data-sweep`

T3 e T4: a varredura, a lista de falhas conhecidas, o workflow diário e a métrica de recusas.

Estado (2026-11-30, conferido localmente; falta o CI):
- **Varredura:** `scenario_tests <árvore> --sweep [--known ARQ] [--failures ARQ]` roda os
  `SWEEP(...)` de `tests/scenario/sw_*.cpp`, cada um num processo filho, como os cenários.
  - Cada caso que falha sai como `@@caso` e é comparado com `tests/scenario/known_failures.txt`.
  - O CI reprova com caso novo, com queda e com caso conhecido que deixou de falhar.
  - São 9 varreduras e cerca de 27 mil casos: 44 s no build nativo e 2 min com ASan e UBSan.

  | Varredura | Casos | Conhecidas | O que confere |
  |---|---|---|---|
  | `shops` | 349 | 0 | cada loja lista e vende cada item com gold suficiente |
  | `quests` | 64 | 10 | cada NPC de quest responde, tem quest no servidor, e NPCs diferentes não rodam a mesma quest |
  | `monsters` | 231 | 8 | dano, EXP e drop de cada monstro do `NPCGener`, contra a curva dos vizinhos de nível |
  | `levels` | 5187 | 0 | EXP, pontos e `LevelItem` do 1 ao máximo, por classe |
  | `skills` | 179 | 0 | cada skill aprendida do mestre e usada |
  | `items` | 4377 | 5 | cada item criado e, quando der, equipado (mortal ou arch), usado e vendido; o cliente vê a vaga certa depois do uso |
  | `refine` | 30 | 0 | as taxas do `SancRate` (PO, PL, Âmago) em 10 mil tentativas, dentro de 4,5 desvios |
  | `combine` | 44 | 0 | cada receita do painel do cliente (o `Mixlist.bin` da camada, com as dos NPCs e as da skill de alquimia), montada como o painel a junta, contra o handler |
  | `map` | 16889 | 2 | cada portal (origem e destino, pelo `_MSG_ReqTeleport`), ponto de gerador e ponto de cidade em casa andável |
- **Recusas (T4):** `w2_tmsrv_rejects_total{handler,motivo}` (`server/tmsrv/core/Rejects.h`,
  [`OPS.md`](OPS.md)).
  - O `ProcessClientMessage` abre cada pedido com o nome do handler.
  - As mensagens de recusa da tabela de textos contam com o nome `_NN_` como motivo, e os pontos
    sem mensagem da tabela chamam `TmReject`.
  - Um tipo de pacote sem handler conta como `sem_handler`.
  - O painel novo no Grafana mostra as 10 maiores, e o alerta `PicoDeRecusas` dispara com mais de
    20 recusas iguais em 10 min (teste no `derust_test.yml`).
  - Cenários `rejects_*`.
- **Defeitos achados e corrigidos** ([`BUGS_LATENTES.md`](BUGS_LATENTES.md)):
  - o uso de item recusado sem reenviar a vaga (o cliente já tinha tirado o item);
  - as recusas caladas do Lindy;
  - o `GetEmptyMobGrid` que conferia a altura do alvo, e não a da casa candidata;
  - a leitura além do fim do `g_pBonusValue` no bônus dos drops (achada pelo UBSan na varredura de
    monstros).
- **Decididas em 2026-11-30** (branch `fix/sweep-decisions`; os conhecidos caíram de 72 para 25):
  1. **Receitas:** o servidor manda e o painel segue.
     - A camada do cliente leva o próprio `Mixlist.bin`, gerado pelo `mixlist_for_client` em
       `tools/global_client_data.py`.
     - Ele tira as 16 receitas que o 7662 não faz e passa a Ailyn, as duas da Lindy e a Joia da
       Recuperação da alquimia às receitas do 7662.
     - Leva a Capa do Odin ao painel dele e acrescenta o Pacote de Oriharucon do Ehre.
     - As grades de 10 PL e de 10 Fragmentos de Alma viram pilhas, e toda receita ganha um ícone.
     - O desbloqueio do arch na Lindy (355 e 370) volta a sair pelo cliente.
     - O launcher deixa de guardar o `Mixlist.bin` do jogador.
  2. **Painel:** o cliente lê o `Mixlist.bin` no formato do Global (200 receitas de 2664 bytes e
     200 grades de 64, com `static_assert`) e escolhe a receita pela vaga clicada. Defeitos em
     [`BUGS_LATENTES.md`](BUGS_LATENTES.md).
  3. **Exp:** o Símio_Inf, os monstros da W2PP com Exp baixa e o dano do EntAmald vão para a curva
     dos vizinhos de nível (`NPC_STATS_FIX`). Guardas, chefes, a torre do castelo e as Viragos da
     guerra ficam como estão (os 8 conhecidos).
  4. **NPCs de quest:**
     - Os que o 7662 não atende (Juli, Juli_, Forseti, Sacerdote Jester, Loki e Kruno) respondem
       `_NN_NoHave_Quest`, que a métrica de recusas conta.
     - O Sobrevivente pede o Selo Trancado.
     - O Perzen grau 10 troca o 4110 pelo cavalo 3989 de 30 dias.
     - As quests do Global entram uma a uma, depois. Os 6 que não têm quest continuam conhecidos,
       com a quest do Global no motivo quando ela existe.
  5. **Cavalos:** a varredura de itens cria os cavalos 3980 a 3989 com a data, como a quest do
     Perzen. As montarias 318 e 332 são modelos de monstro e ficam conhecidas.
  6. **Rotas:** o `NPCGEN_ROUTE_FIX` do `tools/global_server_data.py` tira os 6 pontos de rota da
     W2PP das paredes. Um deles era erro de digitação: o `DestY 378` da Caveira, no lugar de 3788.

### B4 `test/load-bots`

T5, antes da próxima leva de testadores. Decidida em 2026-11-30:

| Tema | Decisão |
|---|---|
| Onde | A rodada longa roda na máquina de desenvolvimento, numa pasta e em portas próprias. A VPS fica de fora: as 2 vCPU de lá são dos testadores |
| Pilha | Inteira, como na VPS: TMSrv, DBSrv, w2db e Postgres. As suspeitas de duplicação, o `item_events` e as gravações pendentes estão no w2db |
| Bot | C++, com a cifra e as estruturas de pacote do `tests/scenario/Harness.cpp`, que usam os headers do servidor |
| CI | Uma rodada curta (uns 30 bots por 10 minutos) no cron noturno da varredura e quando a branch mexer nos bots |
| Ações | Andar, lutar, comprar, trocar, entrar e sair; soltar e pegar item; grupo e chat; morrer, renascer e teleporte; composição e refino |
| Corridas | Parte dos bots força corridas: dois pegando o mesmo item, confirmar e cancelar a troca juntos, cair no meio de uma troca ou de uma compra, compor duas vezes |
| Mundo | Contas inventadas, criadas pelo `ImportUser` com níveis variados. Cada bot caça na área do seu nível e volta à cidade para comprar e trocar |
| Banco | Do zero a cada rodada |
| Aprovação | 100 bots por 4 horas, com ASan e UBSan. Reprova a rodada qualquer alerta das regras da produção (`deploy/prometheus/rules/derust.yml`, num Prometheus local), erro do ASan ou do UBSan, queda, memória crescendo 5% ou mais na última hora, recusa que os bots não provocaram de propósito ou a conferência de itens |
| Itens | No fim, o `item_events` do w2db contra os inventários e cargas gravados: cada item vivo tem origem (drop, compra, composição) e nenhum item destruído continua existindo |
| Teto | Depois da aprovação, no build Release: bots de 100 em 100 até o tick passar de 250 ms (`TickLento`), a memória acabar ou os bots começarem a cair |
| Bugs | Como na B3: os claros são corrigidos na branch, um commit cada, com cenário que os reproduz. O que for regra de jogo vira lista para decidir, e o resto fica nas falhas conhecidas |
| Registro | O runner imprime o relatório. Cada rodada de aprovação entra numa tabela aqui, com data, commit, bots, duração e resultado |
| Ordem | Antes da branch do launcher (64 bits, URL no `.exe`, escolha da pasta, downloads em paralelo, manifest com gzip e ETag) |

#### Rodadas

| Data | Commit | Bots | Duração | Resultado |
|---|---|---|---|---|
| 2026-12-01 | `a771710` | 30 (ASan/UBSan) | 10 min | OK — 0 alertas, 0 erros ASan/UBSan, tick máx. 24 ms, 30/30 inventários = banco, 0 dupes (espelha o CI) |
| 2026-12-01 | `d72344b` | 100 (ASan/UBSan) | 2h07m (7630 s, encurtada de 4 h) | Aprovada (1× `DropItem/Cant_Drop_Here` benigno) — 0 alertas, 0 erros ASan/UBSan, tick máx. 21 ms, memória estável (`TMSrv +0,1%`, `DBSrv +0,0%`, `w2db +0,1%`), 99/99 em jogo = banco, 0 dupes, 50.367 kills, 5 corridas exercitadas |
| 2026-12-02 | `d72344b` | 100→989 (Release, rampa +100/5 min) | 55 min | Teto de slots (`989` online = `MAX_USER - ADMIN_RESERV`), tick máx. 19 ms (limite `TickLento` 250 ms), `TMSrv` 198 MiB / `DBSrv` 122 MiB / `w2db` 32 MiB, 0 alertas, 0 dupes; expôs perda de 707/987 gravações na saída simultânea (`CPSock` 128 KiB), corrigida em `765a340` e `1cbcdba` |
| 2026-12-02 | `1cbcdba` | 989 (Release, rajada 50 logins/s + saída simultânea) | 2 min | OK — 989/989 inventários = banco, 0 `err,add buffer full`, 0 `clo, server receive`, 0 `protocol_error`, tick máx. 35 ms, 0 alertas, 0 dupes |
| 2026-12-03 | `feat/rust-tmsrv-cutover` | 989 (Rust `DBSrv` + `TMSrv` `release-pgo`, rajada 50 logins/s + 5 corridas) | 2 min | OK — 988 online máx., 987/987 com saída limpa = banco, tick máx. 14 ms (8 ms estável), `TMSrv` 210 MiB (`+0,0%`) / `DBSrv` 22 MiB / `w2db` 31 MiB (total 263 MiB vs 352 MiB C++), 0 alertas, 0 dupes, 0 disputados, 145 corridas exercitadas |

A T6 entra junto das correções de cliente que aparecerem, em qualquer branch.
