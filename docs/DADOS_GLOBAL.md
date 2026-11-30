# Dados do WYD Global no cliente

O teste fechado usa os dados do WYD Global (patch 749, instalação em PT). O cliente-alvo é o
7662, então os dois não leem tudo do mesmo jeito. A medição do passo 1 levou o cliente até o
mundo com esses dados, e dela saiu a decisão de **modelo híbrido** (2026-11-27):

- **Fica no 7662:** o protocolo e as tabelas que o servidor também usa (`ItemList`, `SkillData`,
  mobs). Os dados do Global cabem nelas sem perda de conteúdo jogável: nenhum item com nome tem
  índice 6500 ou maior.
- **O cliente lê o formato do Global direto:** os recursos visuais, que só o cliente usa.
  Convertê-los para os formatos do 7662 perdia, na medição, cerca de 641 texturas de modelo, 61
  de efeito e 140 de cenário.
- **Conversão de uma vez:** o que sobra (tabelas compartilhadas, textos PT, somas de conferência,
  lista de servidores) sai de [`tools/global_client_data.py`](../tools/global_client_data.py).

## O que o cliente passou a ler do Global

| Arquivo | Global | 7662 (antes) | No cliente |
|---|---|---|---|
| `UI/UITextureListN.bin`, `Effect/EffectTextureList.bin`, `Mesh/MeshTextureList.bin`, `Env/EnvTextureList3.bin` | registros de 528 bytes: nome em 0..509, caractere de alfa no byte 510 | o próprio `stTextureListInfo` (264 bytes) gravado no arquivo | `ReadTextureListFile` em `render/TextureManager.cpp` lê cada registro e copia nome e alfa |
| Quantidade de texturas (UI, efeito, modelo, cenário) | 512, 600, 3048, 2048 registros | 512, 512, 2048, 512 | `MAX_*_TEXTURE` em `render/TextureManager.h` |
| `Mesh/MeshList.txt` | índices até 3148 | 3048 entradas, sem conferir o índice | `MAX_COMMON_MESH` 4096; índice fora da tabela é registrado no log e ignorado |
| `object.bin` | 4096 máscaras, mesma cifra e mesma soma | 2048 | `MAX_OBJECT_MASK` 4096; `TMObject::RegisterMask` recusa índice fora da tabela |
| `curse.bin` | outro formato, sem contagem | contagem + pares de `stCurse` | contagem que não cabe no arquivo deixa a lista vazia em vez de derrubar o cliente |
| `Env/Field*.trn` (tiles de 12 bytes) | altura, coordenada, coordenada do fundo, reservado, índice do tile (`short`), índice do fundo (`short`), cor; fundos a partir da textura 1024 | índice e coordenada em bytes alternados; fundos a partir da 256 | `FileTileInfo` em `world/TMGround.h`, conferido no desenho do chão do `WYD.exe` do Global |
| `UI/FieldScene2.bin` | dois painéis a mais (90631 "Battlefield" e a barra 90624), visíveis no arquivo | — | a cena de campo os esconde ao carregar |
| `UI/itemicon01..19.wyt`, `itemicon91..94.wyt` | folhas `1000×1000` (grade `10×10` de células `100×100`, `g_itemicon` até `9335`), sem usar `SetIndex: 526` (`35×35`) | 13 folhas até `1300` em `35×35` no `Set 526` | `TextureManager::GetItemIconTexture` carrega `UI\itemicon%02d.wyt` sob demanda pela largura real (`D3DXIMAGE_INFO`), mantendo `35×35` para `efftest.wyt` |

`Mesh/BoneAni4.txt` (até o índice 87, limite 100) e `Mesh/ValidIndex.bin` (exatamente
100 x 186 x 4 bytes) já cabiam e não mudaram.

O `TextureManager` do `WYD.exe` do Global (construtor e leitores) confirma os quatro limites e o
registro de 528 bytes: a lista do cenário é lida como `0x108000` bytes (2048 x 528).

Com o layout de tile do Global, só 520 dos 507.904 tiles dos mapas (0,1%) e 26 fundos apontam para
textura que a instalação não traz. Lidos no layout do 7662, eram 124.532 (os "trechos de chão
brancos" da primeira medição). As tabelas de coordenadas de tile do Global são iguais às do cliente.

O layout de campo do Global não tem 28 dos controles que a cena procura (por exemplo as grades
únicas `G_INV_GRID` e `G_CARGO_GRID`, já substituídas pelas páginas, e o texto de dinheiro 1041).
Os usos que não conferiam o ponteiro foram corrigidos (docs/BUGS_LATENTES.md); os demais já
conferiam.

## O que a ferramenta converte

```
python3 tools/global_client_data.py build "<instalação do Global>" <saída> \
    --status-url http://<ip>:<porta>/serv00.htm --ip <ip do TMSrv>
```

A saída é uma camada com os arquivos que mudam, nos caminhos em que o cliente os procura. Copie a
instalação do Global para uma pasta própria, copie a camada por cima e ponha o `TMProject.exe` na
raiz. A instalação original não é alterada; a ferramenta recusa uma saída dentro dela.

| Arquivo da camada | De onde vem |
|---|---|
| `ItemList.bin`, `SkillData.bin` | layout do Global (14500 x 172 e 248 x 104) levado ao do 7662 por `tools/w2_bin_csv.py`, com o `extraitem.bin` do Global aplicado antes. O relatório lista os campos do Global que não existem no 7662 |
| `Env/AttributeMap.dat` | o do Global com a soma `BASE_GetSum` no fim, que o cliente confere |
| `UI/strdef.bin` | o `Lang/PT/strdef.bin` (texto puro) com XOR 0x5A e soma. O `UI/strdef.bin` do Global é coreano |
| `Itemname.bin`, `itemhelp.dat`, `minimap.dat` | os equivalentes de `Lang/PT/` (na raiz do Global, `Itemname.bin` e `minimap.dat` são coreanos e `itemhelp.dat` tem 4.829 linhas desalinhadas com aspas CSV) |
| `Mixlist.bin` | o do Global com as receitas do TMSrv 7662 (`mixlist_for_client`): tira as que o servidor não faz, passa as outras à receita dele, acrescenta as que faltam e dá um ícone a cada uma (decisão de 30/11/2026, [`TESTES.md`](TESTES.md)) |
| `UI/*.txt`, `Mixhelp.dat` | os textos de `Lang/PT/` (arquivos UTF-16, como `etc.txt`, são convertidos para CP1252; nomes fora do ASCII ficam de fora) |
| `cdata.bin` | as somas de `TMGround::m_nCheckSum` recalculadas dos `Field*.trn` e `Field*.dat`. O `cdata.bin` do Global confere 99 dos 120 `.dat` e nenhum dos 124 `.trn` com as regras deste cliente; sem a correção o campo para com "CheckSum Error" |
| `sn.bin`, `serverlist.bin` | um grupo com um canal no IP dado e o grupo virtual "recomendado", ambos com a URL da página de status do DBSrv |

### Pacote para os jogadores

```
python3 tools/global_client_data.py package "<instalação do Global>" <camada> <TMProject.exe> <saída> \
    --site https://<site do cadastro> [--folder Derust]
```

Grava em `<saída>/Derust/` a pasta pronta para jogar e o `<saída>/Derust.zip` dela. A pasta é a
instalação do Global com a camada por cima, o `TMProject.exe` e um `LEIA-ME.txt` com os passos
para o jogador. O LEIA-ME tem o Visual C++ 2015–2022 x86, de que o `TMProject.exe` precisa, e o
cadastro pelo `/registrar`.

Ficam fora:
- o cliente e o updater originais (`WYD.exe`, `Updater.exe`), porque o Updater baixaria os
  arquivos do Global por cima da camada;
- o launcher Adobe AIR (`WydConfig`, `META-INF`);
- o JProtect: as DLLs e os drivers de kernel `jlock*`;
- o `version.dll`, que o Windows carregaria em qualquer `.exe` da pasta;
- as DLLs que só esses programas usam e o `WYD.log`;
- os nomes fora do ASCII, como um texto de `Lang/PT` em CP850.

`python3 tools/global_client_data.py selftest` confere as conversões e o pacote com os dados
reais de `data/global` (roda no CI).

## Árvore do servidor Linux

```
python3 tools/global_server_data.py build <servidor W2PP> "<instalação do Global>" <destino> \
    --ip <ip do TMSrv> [--extra-ip <ip> ...] [--bin <dir com DBSrv e TMSrv> | --no-binaries]
```

Monta a árvore que o `tools/linux_deploy.py` espera, juntando as duas origens (as duas só são
lidas; o destino tem de ser novo ou vazio):

| Da distribuição W2PP | Do WYD Global |
|---|---|
| `BaseMob`, `BaseSummon`, `npc/`, `NPCGener.txt`, `Settings/`, `gameconfig.txt`, `Language.txt`, `LevelItem.txt`, `InitItem.csv` | `ItemList.bin` e `SkillData.bin` (no layout do 7662, como na camada do cliente), `HeightMap.dat`, `AttributeMap.dat`, `Lang/PT/strdef.bin` |

Os `STRUCT_MOB` de 816 ou 1296 bytes viram os de 1024, e os itens que não existem no ItemList do
Global saem dos mobs e do `LevelItem.txt`. Os textos passam a LF, sem BOM. Os nomes de
`Leader:`/`Follower:` terminados em ponto (aceitos no Windows) perdem o ponto quando o arquivo
sem ponto existe em `npc/`. Contas, personagens, listas administrativas, logs e binários da
origem não são copiados. `--bin` põe os servidores e gera as unidades do systemd (`--user`).

Os NPCs de quest são reconhecidos pelo `_MSG_Quest` pelo `MOB.Merchant` e, com `Merchant` 100, pelo
grau (`EF_GRADE0` do `Equip[0]`). A distribuição W2PP traz vários com o valor errado, e o clique não
fazia nada ou caía na quest de outro NPC. A conversão corrige os da tabela `NPC_MERCHANT_FIX`
(2026-11-29), só quando o valor do arquivo é o esperado:

| NPC | Era | Fica | Quest |
|---|---|---|---|
| Coveiro, Jardineiro | 42 | 100 (graus 0 e 1) | Coveiro, Jardineiro |
| Guarda (ao lado da área dos Elfos) | 42 | 100 (grau 4) | Elfos |
| Patrulha_, Patrulha, Patrulha__ (ao lado das áreas do Submundo) | 42, grau 0 | 100, graus 2, 3 e 15 | Kaizen, Hidra, Molar de Gárgula |
| Chefe_de_Treino | 42 | 100 (grau 16) | etapa 4 da quest de novato |
| Treinador1, 2 e 3 | 100 sem grau (caíam no Coveiro) | 36, 40 e 41 | etapas 1 a 3 da quest de novato |
| Sobrevivente | 42 | 100 (grau 22) | Sobrevivente |
| Mestre_Haby | 42 | 31 | reset de atributos |

O `_MSG_Quest` também passou a exigir o `EF_GRADE0` explícito nos NPCs com `Merchant` 100: Loki e
Sacerdote_Kruno (100 sem grau) caíam no Coveiro e agora ficam sem quest. Seguem sem função conhecida
neste servidor: Loki, Sacerdote_Kruno, SacerdoteJester e Forseti (42), e os NPCs com graus que o
`_MSG_Quest` não trata (Perzen 10, Juli 11 e 12, Camponesa_ 24, Ferreiro_Penado 26).

O Carbuncle_Wind dá os buffs das suas quatro `ShortSkill`, que a distribuição W2PP traz vazias (255).
Nem ela nem o Global registram o conjunto original, então a conversão põe as quatro skills de suporte
da Foema: Haste, Magic Shield, Magic Weapon e Skill Amplify (`NPC_SHORTSKILL_FIX`). O `Language.txt`
da W2PP termina na mensagem 532, e o TMSrv usa até a 537: a conversão acrescenta as que faltam
(`LANGUAGE_MISSING`; sem elas o balão do Carbuncle saía vazio).

Três mobs da distribuição W2PP vêm com atributos editados/quebrados (dano `50` ou `1`, que vira `1`
de dano em qualquer jogador com `Ac >= 200`). A conversão ajusta quando todos os campos do arquivo
batem com os esperados (`NPC_STATS_FIX`, 2026-11-29):

| Mob | Era | Fica | Motivo |
|---|---|---|---|
| `Tauron` | `Ac` 100, `Damage` 50, `Dex` 400, `Exp` 42000 | `Ac` 2500, `Damage` 1450, `Dex` 100, `Exp` 4900 | Batia 1 em jogadores e dava ~8× a EXP dos outros Taurons do Deserto |
| `Dragao_de_Cobre` | `Ac` 50, `Damage` 50 | `Ac` 2200, `Damage` 900 | Batia 1 em jogadores e estava sem defesa |
| `KalintzAmald` | `Damage` 1 | `Damage` 600 | Batia 1 em jogadores (o clone `KalintzAmald_` tem dano 600) |

A recompensa por nível (`LevelItem.txt`, `DoItemLevel`) também teve ajustes (2026-11-29):
- No TMSrv (`DoItemLevel` / `ReadLevelItemConfig`), `type` passou a alinhar com o `LevelItem.txt` (`1` = STR, `2` = INT, `3` = DEX; antes usava `0..3` e deixava builds de STR/HT DEX sem prêmio ou trocadas), ignorando `Con` com fallback pela classe, suportando múltiplos itens no mesmo nível (par de armas do TK) e com fallback para o inventário (`PutItem`) se o baú estiver cheio.
- Na conversão (`LEVEL_ITEM_FIXES`), foram corrigidos os 3 defeitos do `LevelItem.txt` da W2PP: `1195 → 1201` (Manoplas de Anã do TK lvl 119, builds 1–3), `60 3 20 → 60 6 3 20` (Calça Dourada MG do TK lvl 99) e `1466 → 1465` (Peito de Osso Mystic do BM lvl 104, builds 1–3).

O `TMSRV/Run/gameconfig.txt` da distribuição W2PP vem com `DropItem 1`: a conversão força `DropItem 0` (`fix_gameconfig`) para manter desabilitado o drop manual de itens no chão.

`python3 tools/global_server_data.py selftest` confere a conversão e o isolamento com os dados
reais de `data/` (W2PP e Global), com cópias em que planta registros alterados e arquivos que não
podem passar (contas, personagens, logs, binários).

## Página de status dos canais

O DBSrv grava `serv00.htm` (`CReadFiles::UpdateConnection`) com uma linha por TMSrv: a linha k é
a contagem do canal k + 1, ou -1 se o canal não está conectado. O cliente lê a página com
`BASE_ParseUserCount`, que põe a linha k em `nUserCount[k + 1]`, a posição que as cenas usam
para o canal. O formato antigo (`"%d\\n..."` no `sscanf_s`, com a barra invertida literal) só lia
o primeiro número.

## Notas da medição

- **Cliques automatizados:** o botão (`SButton`) só vê o clique se o botão do mouse estiver
  pressionado quando o quadro consulta o DirectInput (`EventTranslator`). Um clique instantâneo
  do `xdotool` se perde; um clique de 1,5 s funciona. Nas listas, o clique instantâneo funcionou
  na medição. Para testes, prefira o atalho `W2_AUTOLOGIN` (`client/src/core/TMAutoLogin.h`).
- **Resultado:** com os arquivos visuais crus do Global, a camada da ferramenta e a música ligada,
  o cliente entra no campo, anda e segue estável (sem "CheckSum Error" nem falha de textura no log).
- **Painel "Battlefield" e textos "Classe":** eram os painéis só do Global (tabela acima). Os
  textos "Classe" são o valor padrão (UIString 137) que o cliente do Global troca em tempo de jogo.
- **"Invalide Item Class 0" no log:** vinha do personagem de teste, criado com o `BaseMob`
  sintético do `tools/server_boot_smoke.py`, que não tem rosto (`Equip[0]`); a classe sai do
  `EF_CLASS` do rosto. Os rostos do ItemList do Global têm `EF_CLASS` certo.
- **Segunda medição, mundo povoado (2026-11-27):** com o servidor montado pela
  `tools/global_server_data.py` e o cliente com a camada, o personagem entra no Campo de Treino
  com o rosto do `BaseMob` real, entre NPCs e monstros. O chão sai sem as placas brancas (layout
  de tile do Global), a HUD sai sem o "Battlefield" e sem a barra "Classe", e o personagem anda.
  O "Invalide Item Class 0" aparece só 3 vezes, ao entrar no campo (a causa real está na nota
  abaixo). O loop básico (spawn, combate, abate, EXP e gravação do personagem) passou com o DBSrv
  e o TMSrv compilados com ASan e UBSan; os defeitos que eles acharam estão em
  docs/BUGS_LATENTES.md.
- **Personagens sem rosto e com corpo de TK (2026-11-28):** o `package` copiava o `extraitem.bin`
  do Global para a pasta dos jogadores. O `BASE_ReadItemList` aplica o `ExtraItem.bin` em registros
  de 2 + 140 bytes, e o do Global tem 2 + 172 (2087 registros, 363138 bytes): lido desalinhado, ele
  sobrescrevia 476 itens do `ItemList.bin`, inclusive os rostos 1, 11, 21 e 31. Sem o `EF_CLASS` do
  rosto, a classe saía 0 ("Invalide Item Class 0"), o `BASE_DefineSkinMeshType` caía no esqueleto 0
  (o do TK) e o rosto vinha de uma malha qualquer: as quatro classes apareciam com o mesmo corpo.
  O servidor estava certo (a Huntress é criada com o rosto 31 e a classe 3). O `extraitem.bin` já
  entra no `ItemList.bin` da camada (`convert_tables`), então o `package` agora o deixa de fora, e o
  cliente ignora, com uma linha no `WYD.log`, um `ExtraItem.bin` cujo tamanho não é múltiplo do
  registro do 7662. Medido no cliente com a pasta do pacote: sem o arquivo, cada classe sai com o
  próprio corpo, rosto e armadura, e o log fica sem "Invalide Item Class".

## Reflexão sobre o modelo híbrido

O modelo híbrido continua sendo a escolha certa para o teste fechado: evita perda de centenas de
texturas e mantém o protocolo e a persistência do servidor estáveis no 7662. O diagnóstico de ícones
e tooltips mostrou, porém, onde esse modelo falha quando aplicado de forma parcial:

1. **Arquivos mortos na raiz do Global (falsos positivos silenciosos):** a instalação do Global mistura
   o que o cliente atual usa (`UI/itemicon%02d.wyt`, `UI/UITextureListN.bin`, `Lang/PT/*`) com
   resíduos congelados da geração 7662/KR (`SetIndex: 526` de `35×35` em `UITextureSetList.txt`,
   `Itemname.bin` e `minimap.dat` em coreano na raiz, `itemhelp.dat` truncado na raiz, `UI/strdef.bin`
   em coreano, `UI/UITextureList.bin`). Como esses arquivos existem, abrem sem erro e seguem quase o
   mesmo cabeçalho, o `TMProject` não avisa nada no log e os consome silenciosamente com lixo visual.
2. **Regra prática de fronteira:**
   - **Tabelas compartilhadas com o servidor (`ItemList`, `SkillData`, `AttributeMap`, `cdata`):**
     conversão offline em `tools/global_client_data.py`.
   - **Recursos visuais ativos do Global (texturas, malhas, tiles, folhas `itemicon%02d`):**
     leitura nativa no `TMProject` guiada pelas dimensões reais do arquivo (ex.: `D3DXIMAGE_INFO` na
     folha de ícones, aceitando tanto `1000×1000` do Global quanto `350×350` legado).
   - **Localização (`Lang/PT/`):** toda leitura (`fopen`/`_open`) na raiz ou em `UI/` precisa de
     auditoria explícita contra `Lang/PT/`, normalizando UTF-16/UTF-8 para CP1252 de 1 byte.
3. **Limites que seguem fora de escopo no híbrido:** sistemas exclusivos do Global (`NUI/*`,
   `CollectionData.bin`, `ArenaVisualData.bin`, `ItemSet.bin`), placeholders `%d` dinâmicos nos
   `itemhelp.dat` de itens de evento recentes (`5184`, `5263`, `5281`).
   Os `QuestSubjects*.txt` do Global (`LLL<TAB>CCCCCC<TAB>GG<TAB>[texto]`) já saem da camada no
   formato da 7662 (`LLL CCCCCC [texto]`): o `LoadMsgText3` só aceita espaço na coluna 10, e com a
   lista vazia o Mestre Grifo derrubava o cliente (2026-11-29). O `AirMove_ShowUI` também passou a
   conferir as linhas antes de usá-las.
