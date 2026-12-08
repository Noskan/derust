#!/usr/bin/env python3
"""Monta, a partir de uma instalação do WYD Global, os arquivos que o nosso cliente (TMProject) lê
de outro jeito.

Modelo híbrido (ver docs/DADOS_GLOBAL.md): o protocolo e as tabelas que o servidor também usa
(ItemList, SkillData) seguem o 7662. Os recursos visuais do Global (listas de textura de 528
bytes, MeshList até 3148, object.bin com 4096 máscaras) o cliente lê direto e não passam por aqui.

O resultado é uma camada: só os arquivos que mudam, nos caminhos relativos em que o cliente os
procura. Copie a instalação do Global para uma pasta própria e copie a camada por cima. A
instalação original não é alterada.

  ItemList.bin, SkillData.bin  layout do Global (14500 x 172 e 248 x 104) levado ao 7662 (6500 x 140
                               e 248 x 96), com XOR 0x5A e o rodapé que o cliente em Release aceita.
                               O extraitem.bin do Global é aplicado antes, como o cliente do Global
                               faz; nenhum ExtraItem.bin é gravado (o do Global tem registros de 174
                               bytes) e o package deixa o do Global fora da pasta dos jogadores.
                               Leitores e conversão: tools/w2_bin_csv.py.
  Env/AttributeMap.dat         o do Global (1 MB) com a soma BASE_GetSum no fim, que o cliente confere.
  UI/strdef.bin                o Lang/PT/strdef.bin (texto puro) com XOR 0x5A e soma BASE_GetSum dos
                               bytes cifrados (BASE_ReadMessageBin). O UI/strdef.bin do Global é coreano.
  Itemname.bin, itemhelp.dat,  os arquivos em português de Lang/PT/, no lugar dos equivalentes em
  minimap.dat                  coreano ou desalinhados que ficam na raiz do Global.
  UI/*.txt, Mixhelp.dat        os textos de Lang/PT/, nos caminhos em que o cliente os abre
                               (arquivos UTF-16, como etc.txt, são convertidos para CP1252; os
                               QuestSubjects*.txt passam das colunas com TAB para as da 7662).
  Mixlist.bin                  as receitas do painel de composição do Global com as do TMSrv 7662
                               (tira as que ele não faz, passa as outras à receita dele, acrescenta
                               as que faltam e dá um ícone a cada uma; mixlist_for_client).
  cdata.bin                    TMGround::m_nCheckSum[64][32] recalculado dos Field*.trn e Field*.dat do
                               Env (o do Global confere 99 de 120 .dat e nenhum .trn). Entradas sem
                               arquivo ficam como no cdata.bin do Global.
  sn.bin, serverlist.bin       um grupo de servidor real com um canal no IP dado e o grupo virtual
                               "recomendado", com a URL da página de status do DBSrv.

O comando package monta a pasta para os jogadores baixarem: a instalação do Global sem o
cliente original e o que só ele usa (WYD.exe, launcher Adobe AIR, Updater, JProtect, version.dll),
com a camada por cima, o TMProject.exe e um LEIA-ME.txt, e o .zip dela. Com --launcher, inclui o
Launcher.exe e o launcher.cfg; a mesma pasta alimenta o client-update (docs/LAUNCHER.md).

Uso:
  python3 tools/global_client_data.py build <instalação do Global> <saída> --status-url <url> --ip <ip>
                                              [--name Global] [--recommended Recomend]
  python3 tools/global_client_data.py package <instalação do Global> <camada> <TMProject.exe> <saída>
                                              --site <url do cadastro> [--folder Derust]
                                              [--launcher <Launcher.exe> --update-url <url>]
  python3 tools/global_client_data.py mixlist <Mixlist.bin do Global> <saída>
  python3 tools/global_client_data.py selftest
"""

import argparse
import os
import re
import shutil
import struct
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import w2_bin_csv as W  # noqa: E402

REPO = Path(__file__).resolve().parent.parent
BASEDEF_CPP = REPO / "client" / "src" / "common" / "Basedef.cpp"
TMCLIENT_TABLES_RS = REPO / "services" / "tmclient-common" / "src" / "tables.rs"

ATTRIBUTE_MAP_SIZE = 1024 * 1024
STRDEF_SIZE = 2000 * 128
CDATA_ENTRIES = 64 * 32
TILE_BYTES = 49152
MAX_GROUND_OBJECTS = 4096
SN_GROUPS = 11
SN_NAME = 9
SERVERLIST_GROUPS = 10
SERVERLIST_SERVERS = 11
SERVERLIST_FIELD = 64


def i32(v):
    return (v + 2**31) % 2**32 - 2**31


def s8(b):
    return b - 256 if b > 127 else b


def tdiv(a, b):
    """Divisão inteira truncada para zero, como em C."""
    q = abs(a) // abs(b)
    return q if (a >= 0) == (b > 0) else -q


def base_getsum(data):
    """BASE_GetSum do cliente (client/src/common/Basedef.cpp), com char com sinal.

    O `else` pertence só ao `if (mod == 5)`: todo byte fora da posição 5 soma também p / 3."""
    s = 0
    for i, u in enumerate(data):
        p = s8(u)
        m = i % 7
        if m == 0:
            s += tdiv(p, 2)
        if m == 1:
            s += p ^ 0xFF
        if m == 2:
            s += 3 * p
        if m == 3:
            s += 2 * p
        if m == 4:
            s -= tdiv(p, 7)
        if m == 5:
            s -= p
        else:
            s += tdiv(p, 3)
    return i32(s)


def attribute_map_with_sum(data):
    if len(data) != ATTRIBUTE_MAP_SIZE:
        raise ValueError(f"AttributeMap.dat com {len(data)} bytes; o esperado é {ATTRIBUTE_MAP_SIZE}")
    return data + struct.pack("<i", base_getsum(data))


def strdef_for_client(plain):
    if len(plain) != STRDEF_SIZE:
        raise ValueError(f"strdef.bin com {len(plain)} bytes; o esperado é {STRDEF_SIZE} (2000 x 128)")
    enc = W.xor(plain, 0x5A)
    return enc + struct.pack("<i", base_getsum(enc))


def ground_object_sum(data):
    """Soma de um Field*.dat como TMObjectContainer::Load: tipo + (int)x + (int)y + (int)altura +
    máscara de cada objeto. Registros de 28 bytes, mais 8 nos tipos 501-506, 511-518 e 520-599."""
    s = 0
    pos = 0
    for _ in range(MAX_GROUND_OBJECTS):
        if pos + 28 > len(data):
            break
        typ, fx, fy, fh, _angle, _tex, mask = struct.unpack_from("<I4f2i", data, pos)
        pos += 28
        s += typ + int(fx) + int(fy) + int(fh) + mask
        if 501 <= typ <= 506 or 511 <= typ <= 518 or 520 <= typ <= 599:
            pos += 8
    return s


def tile_map_sum(data):
    """Soma de um Field*.trn como TMGround::LoadTileMap. Devolve (x, y, soma) com x e y do arquivo."""
    n = min(data[0], 128)
    if len(data) < 3 + n + TILE_BYTES:
        raise ValueError(f"mapa com {len(data)} bytes, curto demais")
    px, py = data[1 + n], data[2 + n]
    tiles = data[3 + n:3 + n + TILE_BYTES]
    return px, py, i32(sum(s8(b) for b in tiles) + px * py)


def make_cdata(env_dir, base):
    """Recalcula o cdata.bin a partir dos mapas de `env_dir`. Devolve (bytes, relatório)."""
    if len(base) < CDATA_ENTRIES * 4:
        raise ValueError(f"cdata.bin base com {len(base)} bytes; o esperado é {CDATA_ENTRIES * 4}")
    table = list(struct.unpack_from(f"<{CDATA_ENTRIES}i", base))
    stats = {"trn": [0, 0], "dat": [0, 0]}
    for name in sorted(os.listdir(env_dir)):
        m = re.fullmatch(r"field(\d\d)(\d\d)\.(trn|dat)", name, re.I)
        if not m:
            continue
        x, y, ext = int(m.group(1)), int(m.group(2)), m.group(3).lower()
        data = (Path(env_dir) / name).read_bytes()
        if ext == "trn":
            px, py, s = tile_map_sum(data)
            idx = py * 32 + px
        else:
            s = i32(ground_object_sum(data) + x * y)
            idx = (32 + y) * 32 + x
        if not 0 <= idx < CDATA_ENTRIES or (ext == "trn" and idx >= 32 * 32):
            continue
        stats[ext][table[idx] == s] += 1
        table[idx] = s
    return struct.pack(f"<{CDATA_ENTRIES}i", *table), stats


def make_sn(real_name, recommended_name):
    """sn.bin lido em NewApp: g_szServerNameList[11][9] e g_nServerCountList[11] (int).

    TMSelectServerScene::InitializeUI mostra o nome i + 1 para a entrada i, e a entrada com a
    maior contagem vira o grupo virtual "recomendado" (m_nAdmitGroup). O grupo real 0 tem
    contagem 1 e o recomendado, 2, como no sn.bin do Global."""
    real = real_name.encode("latin-1")[:SN_NAME - 1]
    recom = recommended_name.encode("latin-1")[:SN_NAME - 1]
    names = [real, real, recom] + [b""] * (SN_GROUPS - 3)
    counts = [1, 2] + [0] * (SN_GROUPS - 2)
    return b"".join(n.ljust(SN_NAME, b"\0") for n in names) + struct.pack(f"<{SN_GROUPS}i", *counts)


def serverlist_key(basedef_path=TMCLIENT_TABLES_RS):
    """Chave de 64 bytes de BASE_InitializeServerList (`SERVER_LIST_CIPHER_KEY` em tmclient-common)."""
    src = Path(basedef_path).read_bytes()
    m_rs = re.search(rb"SERVER_LIST_CIPHER_KEY:\s*\[u8;\s*64\]\s*=\s*\[(.*?)\];", src, re.S)
    if m_rs:
        key = bytes(int(h, 16) for h in re.findall(rb"0x([0-9A-Fa-f]{2})", m_rs.group(1)))
    else:
        m = re.search(rb"char szList\[(?:65)?\] = \{(.*?)\};", src, re.S)
        if not m:
            raise ValueError(f"SERVER_LIST_CIPHER_KEY/szList não encontrado em {basedef_path}")
        body = b"".join(re.findall(rb'"([^"]*)"', m.group(1)))
        hex_bytes = re.findall(rb"\\x([0-9A-Fa-f]{2})", body)
        if hex_bytes and len(hex_bytes) * 4 == len(body):
            key = bytes(int(h, 16) for h in hex_bytes)
        else:
            key = body.decode("utf-8").encode("latin-1")
    if len(key) != SERVERLIST_FIELD:
        raise ValueError(f"chave do serverlist com {len(key)} bytes; o esperado é {SERVERLIST_FIELD}")
    return key


def make_serverlist(url, ip, key):
    """serverlist.bin: 10 grupos x 11 campos de 64 bytes, cada byte somado a key[63 - i].

    Grupo 0: URL da página de status e um canal no IP dado. Grupo 1 (o "recomendado" do sn.bin):
    só a URL, porque o cliente preenche os canais dele."""
    rows = [[b""] * SERVERLIST_SERVERS for _ in range(SERVERLIST_GROUPS)]
    rows[0][0] = url.encode("latin-1")
    rows[0][1] = ip.encode("latin-1")
    rows[1][0] = url.encode("latin-1")
    out = bytearray()
    for row in rows:
        for field in row:
            if len(field) >= SERVERLIST_FIELD:
                raise ValueError(f"campo do serverlist longo demais: {field!r}")
            plain = field.ljust(SERVERLIST_FIELD, b"\0")
            out += bytes((plain[i] + key[63 - i]) & 0xFF for i in range(SERVERLIST_FIELD))
    return bytes(out)


def decode_serverlist(data, key):
    fields = []
    for k in range(0, len(data), SERVERLIST_FIELD):
        chunk = data[k:k + SERVERLIST_FIELD]
        fields.append(bytes((chunk[i] - key[63 - i]) & 0xFF for i in range(SERVERLIST_FIELD)).split(b"\0")[0])
    return [fields[g * SERVERLIST_SERVERS:(g + 1) * SERVERLIST_SERVERS] for g in range(SERVERLIST_GROUPS)]


def find_ci(folder, name):
    """Arquivo `name` em `folder` sem diferenciar maiúsculas (a instalação vem do Windows)."""
    folder = Path(folder)
    if not folder.is_dir():
        return None
    return next((p for p in folder.iterdir() if p.name.lower() == name.lower()), None)


def text_for_client_ansi(raw):
    """Normaliza texto para CP1252 de 1 byte esperado pelos leitores ANSI do TMProject."""
    if raw.startswith((b"\xff\xfe", b"\xfe\xff")):
        return raw.decode("utf-16").encode("cp1252", errors="replace")
    if raw.startswith(b"\xef\xbb\xbf"):
        return raw[3:]
    return raw


QUEST_SUBJECT = re.compile(rb"^(\d{3})\t([0-9A-Fa-f]{6})\t[^\t]*\t(.*?)\t*$")


def quest_subjects_for_client(data):
    """QuestSubjects*.txt do Global: `LLL<TAB>CCCCCC<TAB>GG<TAB>[texto]`. O TMProject (LoadMsgText3,
    LoadMsgText4) só aceita a linha com espaço na coluna 10 e lê o texto dali em diante, como no
    `LLL CCCCCC [texto]` da 7662. A terceira coluna (grupo da quest na interface nova do Global) sai.
    Sem a conversão as listas ficavam vazias e o Mestre Grifo derrubava o cliente."""
    out = []
    for line in data.splitlines():
        m = QUEST_SUBJECT.match(line)
        out.append(m.group(1) + b" " + m.group(2) + b" " + m.group(3) if m else line)
    return b"\r\n".join(out) + (b"\r\n" if data.endswith((b"\n", b"\r")) else b"")


# Mixlist.bin: o painel de composição segue o TMSrv 7662 (decisão de 2026-11-30, docs/TESTES.md).
# O formato do Global (client/src/common/Basedef.h, BASE_ReadMixList): 200 receitas de 2664 bytes
# (+0 posição, +4 cabeça do NPC, +8 X e +12 Y do bloco do mapa em que o NPC fica, +16 resultado,
# +34 tipo da mensagem, +36 oito ingredientes {Access, dINDEX}, +100 custo) e 200 grades de 64 (+4
# texto, +8 quantidade, +12 item de 8 bytes, +24 seis índices em pares de/até, +48 classe e
# posição). Access 0: dINDEX é o item; 1: a grade; 2: as receitas da cabeça dINDEX (um submenu).
MIX_RECIPES, MIX_RECIPE, MIX_GRIDS, MIX_GRID = 200, 2664, 200, 64
MIX_SIZE = MIX_RECIPES * MIX_RECIPE + MIX_GRIDS * MIX_GRID
EF_AMOUNT = 61
MSG_ODIN, MSG_EHRE, MSG_AILYN, MSG_LINDY = 0x2D2, 0x2D3, 0x3B5, 0x2C3
# Os tipos que o TMSrv 7662 trata (os Exec_MSG_CombineItem*).
MIX_HANDLED = {0x3A6: "CombineItem", 0x3B5: "Ailyn", 0x3BA: "Agatha", 0x3C0: "Tiny", 0x2C3: "Lindy", 0x2C4: "Shany",
               0x2D2: "Odin", 0x2D3: "Ehre", 0x2D4: "Extracao", 0x2E1: "Alquimia", 0x2E2: "Odin2"}

# As receitas do Global que o 7662 não faz: sem handler, sem tipo, ou num NPC do 7662 sem receita
# equivalente. Cada uma com a cabeça e o tipo esperados: as correções só valem no arquivo conhecido.
# A cabeça 0 é o painel da skill de alquimia (TMFieldScene::MouseClick_SkillMasterNPC, skill 84).
MIX_DROP = {
    4: (68, 0x2D3, "Ehre: Selo Mágico + 20 PL dá o Estabilizador de Crescimento, que o Ehre 7662 não faz"),
    13: (66, 0x2E6, "Pedra de Amunrá: tipo 0x2e6, sem handler no 7662"),
    43: (66, 0x2E9, "Proteção Divina: tipo 0x2e9, sem handler no 7662"),
    47: (66, 0x2E9, "pedaços de Lac brilhante: tipo 0x2e9, sem handler no 7662"),
    48: (67, 0x2ED, "equipamento +15 de Bahamut: tipo 0x2ed, sem handler no 7662"),
    49: (67, 0x2EF, "equipamento com a Alma do Dragão: tipo 0x2ef, sem handler no 7662"),
    50: (67, 0x2F0, "equipamento +15 de Bahamut: tipo 0x2f0, sem handler no 7662"),
    54: (68, 0x2D3, "Ehre: 2 Estabilizadores + Refinação Abençoada, que o Ehre 7662 não faz"),
    59: (68, 0x2D3, "Ehre: 100 Essências + 100 Estabilizadores, que o Ehre 7662 não faz"),
    62: (67, 0x2C4, "Shany: pedaços de Lac brilhante, que a Shany 7662 não faz"),
    63: (67, 0x000, "sem tipo de mensagem: o painel mandaria o tipo 0"),
    66: (68, 0x3C0, "Tiny: +13, +15 e o Emblema da Valquíria, que o Tiny 7662 não faz"),
    67: (68, 0x3C0, "Tiny: +13, +15 e o Emblema da Valquíria, que o Tiny 7662 não faz"),
    70: (0, 0x3FB, "receita da skill de alquimia com o tipo 0x3fb, sem handler no 7662 (e o resultado 10008, fora do ItemList)"),
    71: (67, 0x2F0, "equipamento +15 de Bahamut: tipo 0x2f0, sem handler no 7662"),
    72: (67, 0x2EF, "armadura de Bahamut: tipo 0x2ef, sem handler no 7662"),
}

# As receitas do Global num NPC do 7662 com os ingredientes de outra receita: passam aos do handler
# do 7662, na ordem das vagas que ele confere. (cabeça, tipo, ingredientes do Global, os do 7662,
# custo novo ou None, motivo).
MIX_REWRITE = {
    17: (0, 0x2E1, ((1, 19), (0, 413)), ((1, 19), (0, 697)), None,
         "Alquimia (Joia da Recuperação): 2 Selos Trancados e uma Safira, não PL (GetMatchCombineAlquimia, receita 3)"),
    11: (55, MSG_AILYN, ((1, 2), (1, 2), (1, 79), (1, 74)), ((1, 2), (1, 2), (0, 1774), (1, 74)), 50000000,
         "Ailyn: dois itens iguais, o 1774 e as 4 joias da classe (GetMatchCombineAilyn), por 50 milhões"),
    37: (67, MSG_LINDY, ((1, 38),), ((1, 4), (1, 4), (0, 4127), (1, 14)), None,
         "Lindy (arch 355): 2 pilhas de 10 PL, o Selo Trancado e 4 PL (Exec_MSG_CombineItemLindy)"),
    38: (67, MSG_LINDY, ((0, 4127), (1, 37)), ((1, 4), (1, 4), (0, 4127), (1, 14)), None,
         "Lindy (arch 370): 2 pilhas de 10 PL, o Selo Trancado e 4 PL (Exec_MSG_CombineItemLindy)"),
}

# Receitas do 7662 num bloco que o cliente não abre (TMFieldScene::MouseClick_MixNPC): vão para o
# painel do NPC que as faz. (cabeça, tipo, bloco do Global, bloco novo, motivo).
MIX_MOVE = {
    26: (67, MSG_ODIN, (2, 2), (25, 13), "a Capa do Odin (receita 11 do GetMatchCombineOdin) ficava no bloco 2,2"),
}

# Receitas do 7662 que o painel do Global não tem, em posições vazias. (cabeça, bloco, tipo,
# resultado, ingredientes, custo, motivo).
MIX_ADD = {
    44: (68, (19, 15), MSG_EHRE, 412, ((1, 1), (1, 23)), 0,
         "Ehre: o Pacote de Oriharucon (2 Safiras e um equipamento +9, receita 1 do GetMatchCombineEhre)"),
}


def _mix_grid_bytes(text, volume, item, effects=()):
    g = bytearray(MIX_GRID)
    struct.pack_into("<iIh", g, 4, text, volume, item)
    for k, (e, v) in enumerate(effects):
        g[14 + 2 * k], g[15 + 2 * k] = e, v
    return bytes(g)


# Grades do Global que o painel do cliente lê de outro jeito: (grade antes, grade depois, motivo).
MIX_GRID_FIX = {
    4: (_mix_grid_bytes(456, 10, 413), _mix_grid_bytes(456, 1, 413, ((EF_AMOUNT, 10),)),
        "10 PL numa pilha (Ehre, Odin e Lindy conferem a quantidade de uma pilha): o painel só aceita a "
        "pilha com EF_AMOUNT na grade; com a quantidade 10 pede 10 PL soltas, que não cabem nas 8 vagas"),
    80: (_mix_grid_bytes(0, 10, 5902), _mix_grid_bytes(0, 1, 5902, ((EF_AMOUNT, 10),)),
         "10 Fragmentos de Alma numa pilha (a receita do Odin com o Emblema da Valquíria): soltos, com os 4 "
         "outros itens, seriam 16 itens para 8 vagas"),
}


def _mix_head(data, i):
    return struct.unpack_from("<I", data, i * MIX_RECIPE + 4)[0]


def _mix_msg(data, i):
    return struct.unpack_from("<H", data, i * MIX_RECIPE + 34)[0]


def _mix_used(data, i):
    """Registro com receita: o +0 (a posição) vem preenchido também nos vazios."""
    return any(data[i * MIX_RECIPE + 4:(i + 1) * MIX_RECIPE])


def _mix_needs(data, i):
    return tuple(struct.unpack_from("<ii", data, i * MIX_RECIPE + 36 + 8 * k) for k in range(8))


def _mix_set_needs(data, i, needs):
    for k in range(8):
        a, d = needs[k] if k < len(needs) else (0, 0)
        struct.pack_into("<ii", data, i * MIX_RECIPE + 36 + 8 * k, a, d)


def _mix_icon(data, i, depth=0):
    """O ícone da receita sem resultado: o primeiro item concreto dos ingredientes (o item, o item
    da grade ou o começo da primeira faixa dela); num submenu, o da primeira receita dele."""
    for a, d in _mix_needs(data, i):
        if a == 0 and d > 0:
            return d
        if a == 1 and 0 < d < MIX_GRIDS:
            o = MIX_RECIPES * MIX_RECIPE + d * MIX_GRID
            item = struct.unpack_from("<h", data, o + 12)[0]
            low = struct.unpack_from("<I", data, o + 24)[0]
            if item > 0 or low > 0:
                return item if item > 0 else low
        if a == 2 and depth == 0:
            for j in range(MIX_RECIPES):
                if _mix_head(data, j) == d and struct.unpack_from("<ii", data, j * MIX_RECIPE + 8) == (0, 0):
                    icon = _mix_icon(data, j, 1)
                    if icon:
                        return icon
    return 0


def mixlist_for_client(data):
    """O Mixlist.bin do Global com as receitas do TMSrv 7662: tira as que o servidor não faz, passa
    as que ele faz de outro jeito à receita dele, leva ao painel do NPC as que ficavam num bloco
    que o cliente não abre e acrescenta as que faltam. Toda receita ganha um resultado: o painel
    mostra o ícone dele e não abre a receita com o resultado 0. Devolve (bytes, quantas de cada)."""
    if len(data) != MIX_SIZE:
        raise ValueError(f"Mixlist.bin com {len(data)} bytes, esperava {MIX_SIZE} (o formato do Global)")
    out = bytearray(data)
    R = MIX_RECIPE

    def expect(i, head, msg):
        h, m = _mix_head(out, i), _mix_msg(out, i)
        if (h, m) != (head, msg):
            raise ValueError(f"Mixlist.bin: a receita {i} tem a cabeça {h} e o tipo 0x{m:x}, esperava {head} e 0x{msg:x}")

    for g, (old, new, _why) in MIX_GRID_FIX.items():
        o = MIX_RECIPES * R + g * MIX_GRID
        if bytes(out[o:o + MIX_GRID]) != old:
            raise ValueError(f"Mixlist.bin: a grade {g} não é a do Global")
        out[o:o + MIX_GRID] = new
    for i, (head, msg, _why) in MIX_DROP.items():
        expect(i, head, msg)
        out[i * R + 4:(i + 1) * R] = bytes(R - 4)
    for i, (head, msg, old, new, cost, _why) in MIX_REWRITE.items():
        expect(i, head, msg)
        if _mix_needs(out, i) != tuple(old) + ((0, 0),) * (8 - len(old)):
            raise ValueError(f"Mixlist.bin: a receita {i} não tem os ingredientes do Global")
        _mix_set_needs(out, i, new)
        if cost is not None:
            struct.pack_into("<I", out, i * R + 100, cost)
    for i, (head, msg, old, new, _why) in MIX_MOVE.items():
        expect(i, head, msg)
        if struct.unpack_from("<ii", out, i * R + 8) != old:
            raise ValueError(f"Mixlist.bin: a receita {i} não fica no bloco {old}")
        struct.pack_into("<ii", out, i * R + 8, *new)
    for i, (head, xy, msg, result, needs, cost, _why) in MIX_ADD.items():
        if _mix_used(out, i):
            raise ValueError(f"Mixlist.bin: a receita {i} não está vazia")
        struct.pack_into("<iIiih", out, i * R, i, head, xy[0], xy[1], result)
        struct.pack_into("<H", out, i * R + 34, msg)
        _mix_set_needs(out, i, needs)
        struct.pack_into("<I", out, i * R + 100, cost)
    icons = 0
    for i in range(1, MIX_RECIPES):
        if _mix_used(out, i) and struct.unpack_from("<h", out, i * R + 16)[0] == 0:
            icon = _mix_icon(out, i)
            if not icon:
                raise ValueError(f"Mixlist.bin: a receita {i} não tem ingrediente para o ícone")
            struct.pack_into("<h", out, i * R + 16, icon)
            icons += 1
    for i in range(1, MIX_RECIPES):
        if _mix_used(out, i) and _mix_msg(out, i) not in MIX_HANDLED:
            raise ValueError(f"Mixlist.bin: a receita {i} manda o tipo 0x{_mix_msg(out, i):x}, que o TMSrv não trata")
    return bytes(out), {"tiradas": len(MIX_DROP), "reescritas": len(MIX_REWRITE), "movidas": len(MIX_MOVE),
                        "acrescentadas": len(MIX_ADD), "ícones": icons}


def convert_tables(src, dst):
    items, trailer = W.read_table(src / "ItemList.bin", W.G_ITEM_FMT, W.G_MAX_ITEMLIST, "ItemList.bin")
    extra = find_ci(src, "extraitem.bin")
    applied = 0
    if extra:
        applied, _rest = W.apply_extra(items, extra, rec=W.G_ITEM_FMT)
    lost = {}
    beyond = sum(1 for r in items[W.MAX_ITEMLIST:] if r[0].rstrip(b"\0"))
    out = [W.global_item_to_client(r, lost) for r in items[:W.MAX_ITEMLIST]]
    body = b"".join(W.ITEM_FMT.pack(*r) for r in out)
    (dst / "ItemList.bin").write_bytes(W.xor(body, 0x5A) + struct.pack("<i", W.ITEMLIST_CLIENT_TRAILER))
    print(f"ItemList.bin: {len(out)} itens; extraitem aplicado em {applied}; {beyond} itens com nome de "
          f"{W.MAX_ITEMLIST} em diante ficaram de fora; rodapé original {trailer:#x}")
    for k, v in sorted(lost.items()):
        print(f"  perdido: {k} em {v} item(ns)")

    spells, strailer = W.read_table(src / "SkillData.bin", W.G_SPELL_FMT, W.MAX_SPELL_LIST, "SkillData.bin")
    slost = {}
    sout = [W.global_spell_to_client(r, i, slost) for i, r in enumerate(spells)]
    sbody = b"".join(W.SPELL_FMT.pack(*r) for r in sout)
    (dst / "SkillData.bin").write_bytes(W.xor(sbody, 0x5A) + struct.pack("<i", strailer or 0))
    print(f"SkillData.bin: {len(sout)} skills")
    for k, v in sorted(slost.items()):
        print(f"  perdido: {k} em {v} skill(s)")


def build(src, dst, status_url, ip, name, recommended):
    src, dst = Path(src), Path(dst)
    if not (src / "ItemList.bin").is_file():
        raise ValueError(f"{src} não parece uma instalação do WYD Global (falta ItemList.bin)")
    if dst.exists() and any(dst.iterdir()):
        raise ValueError(f"{dst} já existe e não está vazia")
    if dst.resolve().is_relative_to(src.resolve()):
        raise ValueError("a saída não pode ficar dentro da instalação do Global")
    (dst / "UI").mkdir(parents=True, exist_ok=True)
    (dst / "Env").mkdir(exist_ok=True)

    convert_tables(src, dst)

    env = find_ci(src, "Env")
    attr = find_ci(env, "AttributeMap.dat")
    (dst / "Env" / "AttributeMap.dat").write_bytes(attribute_map_with_sum(attr.read_bytes()))
    print("Env/AttributeMap.dat: soma acrescentada")

    pt = find_ci(find_ci(src, "Lang"), "PT")
    if pt is None:
        raise ValueError(f"{src}: pasta Lang/PT não encontrada")
    (dst / "UI" / "strdef.bin").write_bytes(strdef_for_client(find_ci(pt, "strdef.bin").read_bytes()))
    itemname = find_ci(pt, "Itemname.bin")
    if itemname is None:
        raise ValueError(f"{pt}: Itemname.bin não encontrado")
    shutil.copyfile(itemname, dst / "Itemname.bin")
    itemhelp = find_ci(pt, "itemhelp.dat")
    if itemhelp is None:
        raise ValueError(f"{pt}: itemhelp.dat não encontrado")
    shutil.copyfile(itemhelp, dst / "itemhelp.dat")
    minimap = find_ci(pt, "minimap.dat")
    if minimap:
        shutil.copyfile(minimap, dst / "minimap.dat")
    texts = sorted(p for p in pt.iterdir() if p.suffix.lower() == ".txt" and p.name.isascii())
    for p in texts:
        data = text_for_client_ansi(p.read_bytes())
        if re.fullmatch(r"questsubjects\d*\.txt", p.name.lower()):
            data = quest_subjects_for_client(data)
        (dst / "UI" / p.name).write_bytes(data)
    mixhelp = find_ci(pt, "Mixhelp.dat")
    if mixhelp:
        shutil.copyfile(mixhelp, dst / "Mixhelp.dat")
    mixlist = find_ci(src, "Mixlist.bin")
    if mixlist is None:
        raise ValueError(f"{src}: Mixlist.bin não encontrado")
    mix, counts = mixlist_for_client(mixlist.read_bytes())
    (dst / "Mixlist.bin").write_bytes(mix)
    print("Mixlist.bin: receitas do TMSrv 7662 (" + ", ".join(f"{n} {k}" for k, n in counts.items()) + ")")
    print(f"UI/strdef.bin, Itemname.bin, itemhelp.dat{', minimap.dat' if minimap else ''} e {len(texts)} textos de Lang/PT")

    base = find_ci(src, "cdata.bin")
    cdata, stats = make_cdata(env, base.read_bytes())
    (dst / "cdata.bin").write_bytes(cdata)
    print(f"cdata.bin: entradas que o do Global já tinha certas / recalculadas: "
          f".trn {stats['trn'][1]}/{sum(stats['trn'])}, .dat {stats['dat'][1]}/{sum(stats['dat'])}")

    (dst / "sn.bin").write_bytes(make_sn(name, recommended))
    (dst / "serverlist.bin").write_bytes(make_serverlist(status_url, ip, serverlist_key()))
    print(f"sn.bin e serverlist.bin: grupo {name!r}, canal 1 em {ip}, status em {status_url}")
    return 0


# Da instalação do Global, o que o TMProject não abre e não deve ir para os jogadores: o cliente e o
# updater originais (o Updater baixaria os arquivos do Global por cima da camada), o launcher Adobe
# AIR, o JProtect (DLLs e drivers de kernel jlock), o version.dll (o Windows o carrega em qualquer
# .exe da pasta), as DLLs que só eles usam e o log local. Nomes da raiz, sem diferenciar maiúsculas.
PACKAGE_EXCLUDE = {n.lower() for n in (
    "WYD.exe", "WYD.log", "Updater.exe", "Updater.exe.config", "Launcher.hat", "ls_version.nfo",
    "Adobe AIR", "META-INF", "mimetype", "WydConfig.exe", "WydConfig.swf", "config.json",
    "config_settings.json", "config_settings_origem.json", "JCore.dll", "JProtectDll.dll",
    "jlock101.sys", "jlock101.VXD", "jlock102.sys", "jlock102.VXD", "version.dll", "JPGLib.dll",
    "d3dx9_42.dll", "Newtonsoft.Json.dll", "Newtonsoft.Json.xml", "System.IO.Compression.dll",
    "System.IO.Compression.ZipFile.dll",
    # Já aplicado no ItemList.bin da camada (convert_tables). Os registros do Global têm 174 bytes; o
    # BASE_ReadItemList do cliente lê 142 e, desalinhado, sobrescreve 476 itens, inclusive os rostos
    # 1, 11, 21 e 31: o personagem perde o EF_CLASS, cai no esqueleto do TK e fica sem rosto.
    "extraitem.bin",
)}

README = """DERUST - teste fechado
======================

1. Requisitos
   - Windows 10 ou 11.
   - Microsoft Visual C++ 2015-2022, versao x86 (instale a x86 mesmo com Windows 64 bits):
     https://aka.ms/vs/17/release/vc_redist.x86.exe

2. Instalacao
   Extraia a pasta {folder} inteira para um lugar seu, por exemplo C:\\Jogos\\{folder}.
   Nao rode o jogo de dentro do .zip.

3. Conta
   - Peca um convite a um GM no Discord.
   - No Discord, use /registrar. O link que chega vale 30 minutos e uma vez so.
   - Na pagina ({site}), escolha o nome da conta (ate 15 letras e numeros) e a senha.

4. Jogar
{play}   O Windows pode avisar "editor desconhecido": clique em "Mais informacoes" e em
   "Executar assim mesmo".

5. Bugs
   No chat do jogo: /bug o que aconteceu
"""


README_PLAY = """   Abra o TMProject.exe. No primeiro login o jogo pede a senha numerica.
"""
README_PLAY_LAUNCHER = """   Abra o Launcher.exe. Ele baixa as atualizacoes do jogo e, no fim, libera o botao
   Jogar. Abra sempre pelo Launcher.exe: assim voce nao precisa baixar o .zip de novo.
   No primeiro login o jogo pede a senha numerica.
"""


def package(src, layer, exe, dst, site, folder, launcher=None, update_url=None):
    """Monta a pasta dos jogadores. Com `launcher` e `update_url`, inclui o Launcher.exe
    (services/launcher) e o launcher.cfg com a URL da atualização (docs/LAUNCHER.md)."""
    import zipfile

    src, layer, exe, dst = Path(src), Path(layer), Path(exe), Path(dst)
    if (launcher is None) != (update_url is None):
        raise ValueError("--launcher e --update-url vão juntos")
    if launcher is not None and not Path(launcher).is_file():
        raise ValueError(f"não achei {launcher}")
    if not (src / "ItemList.bin").is_file():
        raise ValueError(f"{src} não parece uma instalação do WYD Global (falta ItemList.bin)")
    if not (layer / "serverlist.bin").is_file():
        raise ValueError(f"{layer} não parece a camada do build (falta serverlist.bin)")
    if not exe.is_file():
        raise ValueError(f"não achei {exe}")
    if dst.exists() and any(dst.iterdir()):
        raise ValueError(f"{dst} já existe e não está vazia")
    if dst.resolve().is_relative_to(src.resolve()):
        raise ValueError("a saída não pode ficar dentro da instalação do Global")
    root = dst / folder
    root.mkdir(parents=True)

    # Nomes fora do ASCII (um texto de Lang/PT em CP850) viram lixo no Explorer e o cliente não os
    # abre: ficam fora.
    skipped = []

    def copy_tree(base, top_exclude):
        n = 0
        for p in sorted(base.rglob("*")):
            rel = p.relative_to(base)
            if rel.parts[0].lower() in top_exclude:
                continue
            if not rel.as_posix().isascii():
                skipped.append(rel.as_posix().encode("ascii", "replace").decode())
                continue
            out = root / rel
            if p.is_dir():
                out.mkdir(exist_ok=True)
            else:
                out.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(p, out)
                n += 1
        return n

    n = copy_tree(src, PACKAGE_EXCLUDE)
    print(f"{folder}: {n} arquivos do Global")
    n = copy_tree(layer, {"tmproject.exe"})
    print(f"{folder}: {n} arquivos da camada por cima")
    shutil.copyfile(exe, root / "TMProject.exe")
    if launcher is not None:
        shutil.copyfile(launcher, root / "Launcher.exe")
        (root / "launcher.cfg").write_bytes(f"url = {update_url}\r\n".encode("ascii"))
    play = README_PLAY if launcher is None else README_PLAY_LAUNCHER
    (root / "LEIA-ME.txt").write_bytes(
        README.format(folder=folder, site=site, play=play).replace("\n", "\r\n").encode("ascii"))
    for s in skipped:
        print(f"  fora do pacote (nome fora do ASCII): {s}")

    archive = dst / f"{folder}.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        for p in sorted(root.rglob("*")):
            if p.is_file():
                z.write(p, p.relative_to(dst).as_posix())
    print(f"{archive}: {archive.stat().st_size / 2**20:.0f} MB")
    return 0


def selftest():
    import contextlib
    import io
    import zipfile

    failures = []

    def check(ok, what):
        if not ok:
            failures.append(what)

    # BASE_GetSum: valores calculados à mão a partir do código C.
    check(base_getsum(b"\x02") == 1, "getsum [2]")                     # 2/2 + 2/3
    check(base_getsum(b"\x00\x00") == 255, "getsum [0,0]")              # 0 ^ 0xFF na posição 1
    check(base_getsum(b"\x00\x00\x00\x00\x00\x07") == 248, "getsum posição 5 sem o /3")
    check(base_getsum(b"\xf7") == -7, "getsum com sinal e divisão truncada")  # -9/2 + -9/3
    check(base_getsum(b"\x00" * 9) == 510, "getsum volta à posição 1 depois de 7")

    glob = REPO / "data" / "global"
    pt = glob / "Lang" / "PT"

    # strdef e AttributeMap reais (docs/TESTES.md).
    plain = (pt / "strdef.bin").read_bytes()
    out = strdef_for_client(plain)
    check(len(out) == STRDEF_SIZE + 4, "strdef tamanho")
    check(W.xor(out[:-4], 0x5A) == plain, "strdef XOR")
    check(struct.unpack("<i", out[-4:])[0] == base_getsum(out[:-4]), "strdef soma dos bytes cifrados")

    attr = (glob / "Env" / "AttributeMap.dat").read_bytes()
    out = attribute_map_with_sum(attr)
    check(out[:-4] == attr and struct.unpack("<i", out[-4:])[0] == base_getsum(attr), "AttributeMap soma")
    try:
        attribute_map_with_sum(attr[:-1])
        check(False, "AttributeMap curto aceito")
    except ValueError:
        pass

    # cdata.bin dos mapas reais. O cdata.bin do Global confere 99 dos 120 .dat e nenhum dos 124 .trn
    # com as regras deste cliente (docs/DADOS_GLOBAL.md): as 99 somas iguais validam o cálculo do
    # .dat com os dados do próprio jogo.
    base = (glob / "cdata.bin").read_bytes()
    cdata, stats = make_cdata(glob / "Env", base)
    check(stats == {"trn": [124, 0], "dat": [21, 99]}, f"cdata relatório {stats}")
    again, stats2 = make_cdata(glob / "Env", cdata)
    check(again == cdata and stats2 == {"trn": [0, 124], "dat": [0, 120]}, "cdata recalculado confere tudo")
    check(cdata[(32 + 32) * 32 * 4:] == base[(32 + 32) * 32 * 4:], "cdata mantém as entradas sem mapa")

    sn = make_sn("Global", "Recomendado")
    check(len(sn) == SN_GROUPS * SN_NAME + SN_GROUPS * 4, "sn tamanho")
    check(sn[:9] == b"Global\0\0\0" and sn[18:27] == b"Recomend\0", "sn nomes (8 caracteres)")
    check(struct.unpack_from(f"<{SN_GROUPS}i", sn, SN_GROUPS * SN_NAME)[:3] == (1, 2, 0), "sn contagens")

    key = bytes((i * 37 + 11) & 0xFF for i in range(SERVERLIST_FIELD))
    data = make_serverlist("http://10.0.0.1/serv00.htm", "10.0.0.2", key)
    check(len(data) == SERVERLIST_GROUPS * SERVERLIST_SERVERS * SERVERLIST_FIELD, "serverlist tamanho")
    rows = decode_serverlist(data, key)
    check(rows[0][0] == b"http://10.0.0.1/serv00.htm" and rows[0][1] == b"10.0.0.2", "serverlist grupo 0")
    check(rows[1][0] == b"http://10.0.0.1/serv00.htm" and rows[1][1] == b"", "serverlist grupo recomendado")
    check(all(f == b"" for g in rows[2:] for f in g), "serverlist resto vazio")
    expected_key = bytes.fromhex(
        "a4a1a4a4a4a7a4a9a4b1a4b2a4b5a4b7"
        "a4b8a4baa4bba4bca4bda4bea4bfa4c1"
        "a4c3a4c5a4c7a4cba4cca4d0a4d1a4d3"
        "a4bfa4c4a4d3a4c7a4ccb0a1b3aab4d9"
    )
    check(serverlist_key() == expected_key, "chave do serverlist lida de tmclient-common")

    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        # A instalação é uma cópia de data/global com marcadores do que a ferramenta não pode usar
        # nem empacotar (os conteúdos são marcadores, não dados de jogo).
        g = tmp / "Global"
        shutil.copytree(glob, g)
        planted = ("WYD.exe", "version.dll", "Adobe AIR/a.dll", "Lang/PT/atualizações.txt")
        for rel in planted:
            (g / rel).parent.mkdir(parents=True, exist_ok=True)
            (g / rel).write_bytes(b"marcador")
        built = tmp / "built_layer"
        with contextlib.redirect_stdout(io.StringIO()):
            build(g, built, "http://10.0.0.1/serv00.htm", "10.0.0.2", "Global", "Recomend")
        for name in ("Itemname.bin", "itemhelp.dat", "minimap.dat", "Mixhelp.dat"):
            check((built / name).read_bytes() == (pt / name).read_bytes(), f"build copia Lang/PT/{name}")
        etc = (pt / "etc.txt").read_bytes()
        check(etc.startswith(b"\xff\xfe") and (built / "UI/etc.txt").read_bytes()
              == etc.decode("utf-16").encode("cp1252", errors="replace"), "build converte UTF-16 para CP1252")
        check(not any(not p.name.isascii() for p in (built / "UI").iterdir()), "build ignora .txt com nome fora do ASCII")
        for name in sorted(p.name for p in pt.iterdir() if re.fullmatch(r"questsubjects\d*\.txt", p.name.lower())):
            src_lines = (pt / name).read_bytes().splitlines()
            quest = (built / "UI" / name).read_bytes().splitlines()
            fmt = [i for i, l in enumerate(src_lines) if QUEST_SUBJECT.match(l)]
            check(len(quest) == len(src_lines) and fmt and all(quest[i][10:11] == b" " and b"\t" not in quest[i]
                                                                 for i in fmt),
                  f"{name} no formato da 7662 ({len(fmt)} de {len(src_lines)} linhas)")
        check(quest_subjects_for_client(b"texto livre\r\n") == b"texto livre\r\n", "QuestSubjects mantém linha fora do formato")
        items = (built / "ItemList.bin").read_bytes()
        check(len(items) == W.MAX_ITEMLIST * W.ITEM_FMT.size + 4
              and struct.unpack("<i", items[-4:])[0] == W.ITEMLIST_CLIENT_TRAILER, "ItemList.bin no layout do 7662")
        check(W.ITEM_FMT.unpack_from(W.xor(items[:-4], 0x5A), 400 * W.ITEM_FMT.size)[0].split(b"\0")[0]
              == b"Healing_Potion(S)", "ItemList.bin: item 400 é a poção")
        check((built / "cdata.bin").read_bytes() == cdata, "build grava o cdata recalculado")
        rows = decode_serverlist((built / "serverlist.bin").read_bytes(), serverlist_key())
        check(rows[0][:2] == [b"http://10.0.0.1/serv00.htm", b"10.0.0.2"], "build grava o serverlist")

        layer, out = tmp / "camada", tmp / "pacote"
        shutil.copytree(built, layer)
        (layer / "TMProject.exe").write_bytes(b"exe antigo")
        (tmp / "novo.exe").write_bytes(b"exe")
        with contextlib.redirect_stdout(io.StringIO()):
            package(g, layer, tmp / "novo.exe", out, "https://exemplo", "D")
        names = set(zipfile.ZipFile(out / "D.zip").namelist())
        want = ({f"D/{p.relative_to(glob).as_posix()}" for p in glob.rglob("*")
                 if p.is_file() and p.relative_to(glob).parts[0].lower() not in PACKAGE_EXCLUDE}
                | {f"D/{p.relative_to(built).as_posix()}" for p in built.rglob("*") if p.is_file()}
                | {"D/TMProject.exe", "D/LEIA-ME.txt"})
        check("D/extraitem.bin" not in names and "D/WYD.exe" not in names and "D/Adobe AIR/a.dll" not in names,
              "package sem o extraitem.bin do Global, o WYD.exe e o Adobe AIR")
        check(names == want, f"package conteúdo: sobra {sorted(names - want)[:5]}, falta {sorted(want - names)[:5]}")
        check((out / "D/serverlist.bin").read_bytes() == (built / "serverlist.bin").read_bytes()
              and (out / "D/ItemList.bin").read_bytes() == items, "package camada por cima")
        check((out / "D/TMProject.exe").read_bytes() == b"exe", "package TMProject.exe dado")
        readme = (out / "D/LEIA-ME.txt").read_bytes()
        check(b"(https://exemplo)" in readme and readme.count(b"\n") == readme.count(b"\r\n"),
              "package LEIA-ME com o site e CRLF")
        check(b"Abra o TMProject.exe" in readme, "package sem launcher manda abrir o TMProject.exe")

        (tmp / "Launcher.exe").write_bytes(b"launcher")
        out2 = tmp / "pacote2"
        with contextlib.redirect_stdout(io.StringIO()):
            package(g, layer, tmp / "novo.exe", out2, "https://exemplo", "D",
                    tmp / "Launcher.exe", "https://exemplo/update/")
        names = set(zipfile.ZipFile(out2 / "D.zip").namelist())
        check({"D/Launcher.exe", "D/launcher.cfg"} <= names, f"package com launcher {sorted(names)[:5]}")
        check((out2 / "D/launcher.cfg").read_bytes() == b"url = https://exemplo/update/\r\n", "launcher.cfg com a URL")
        check(b"Abra o Launcher.exe" in (out2 / "D/LEIA-ME.txt").read_bytes(), "LEIA-ME manda abrir o Launcher.exe")
        try:
            package(g, layer, tmp / "novo.exe", tmp / "pacote3", "https://exemplo", "D",
                    tmp / "Launcher.exe", None)
            check(False, "package recusa --launcher sem --update-url")
        except ValueError:
            pass

    # Mixlist.bin: as receitas do TMSrv 7662 no arquivo real do Global.
    mix_src = (glob / "Mixlist.bin").read_bytes()
    mix, counts = mixlist_for_client(mix_src)
    R, base = MIX_RECIPE, MIX_RECIPES * MIX_RECIPE
    check(len(mix) == MIX_SIZE, "mixlist tamanho")
    check(all(not _mix_used(mix, i) for i in MIX_DROP), "mixlist receitas tiradas vazias")
    check(_mix_needs(mix, 37)[:4] == ((1, 4), (1, 4), (0, 4127), (1, 14)), "mixlist Lindy com a receita do 7662")
    check(struct.unpack_from("<I", mix, 11 * R + 100)[0] == 50000000, "mixlist Ailyn por 50 milhões")
    check(_mix_needs(mix, 17)[:2] == ((1, 19), (0, 697)), "mixlist Joia da Recuperação com a Safira")
    check(struct.unpack_from("<ii", mix, 26 * R + 8) == (25, 13), "mixlist Capa do Odin no bloco do Odin")
    check(struct.unpack_from("<iIiih", mix, 44 * R) == (44, 68, 19, 15, 412) and _mix_msg(mix, 44) == MSG_EHRE,
          "mixlist Pacote de Oriharucon no Ehre")
    check(mix[base + 4 * MIX_GRID:base + 5 * MIX_GRID] == MIX_GRID_FIX[4][1], "mixlist grade das 10 PL em pilha")
    heads = [i for i in range(1, MIX_RECIPES) if _mix_used(mix, i)]
    check(len(heads) == 59 - len(MIX_DROP) + len(MIX_ADD), f"mixlist {len(heads)} receitas")
    check(_mix_msg(mix, 14) == 0x2E1 and _mix_head(mix, 14) == 0, "mixlist receitas da skill de alquimia ficam")
    check(all(struct.unpack_from("<h", mix, i * R + 16)[0] > 0 for i in heads), "mixlist toda receita com resultado")
    check(all(_mix_msg(mix, i) in MIX_HANDLED for i in heads), "mixlist só tipos com handler")
    check(struct.unpack_from("<h", mix, 8 * R + 16)[0] == 2441, "mixlist ícone do submenu das almas")
    for bad in (mix_src[:-1], mix):
        try:
            mixlist_for_client(bad)
            check(False, "mixlist aceitou um arquivo que não é o do Global")
        except ValueError:
            pass

    for f in failures:
        print(f"FALHA {f}")
    if failures:
        return 1
    print("global_client_data: selftest OK")
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build", help="grava a camada de arquivos convertidos")
    b.add_argument("src", help="instalação do WYD Global (só leitura)")
    b.add_argument("dst", help="pasta de saída, nova ou vazia")
    b.add_argument("--status-url", required=True, help="URL da página de status do DBSrv (serv00.htm)")
    b.add_argument("--ip", required=True, help="IP do TMSrv (canal 1)")
    b.add_argument("--name", default="Global", help="nome do grupo de servidor (até 8 caracteres)")
    b.add_argument("--recommended", default="Recomend", help="nome do grupo recomendado (até 8 caracteres)")
    k = sub.add_parser("package", help="monta a pasta e o .zip para os jogadores")
    k.add_argument("src", help="instalação do WYD Global (só leitura)")
    k.add_argument("layer", help="a saída do build")
    k.add_argument("exe", help="o TMProject.exe (Release)")
    k.add_argument("dst", help="pasta de saída, nova ou vazia")
    k.add_argument("--site", required=True, help="endereço do site do cadastro, para o LEIA-ME")
    k.add_argument("--folder", default="Derust", help="nome da pasta do jogo (e do .zip)")
    k.add_argument("--launcher", help="o Launcher.exe (services/launcher), com --update-url")
    k.add_argument("--update-url", help="URL da pasta do manifest, gravada no launcher.cfg")
    m = sub.add_parser("mixlist", help="grava só o Mixlist.bin com as receitas do TMSrv (a varredura de composição)")
    m.add_argument("src", help="o Mixlist.bin do Global")
    m.add_argument("dst", help="o arquivo de saída")
    sub.add_parser("selftest", help="confere as conversões com os dados de data/global")
    args = ap.parse_args()
    try:
        if args.cmd == "selftest":
            return selftest()
        if args.cmd == "mixlist":
            out, counts = mixlist_for_client(Path(args.src).read_bytes())
            Path(args.dst).parent.mkdir(parents=True, exist_ok=True)
            Path(args.dst).write_bytes(out)
            print(f"{args.dst}: " + ", ".join(f"{n} {k}" for k, n in counts.items()))
            return 0
        if args.cmd == "package":
            return package(args.src, args.layer, args.exe, args.dst, args.site, args.folder,
                           args.launcher, args.update_url)
        return build(args.src, args.dst, args.status_url, args.ip, args.name, args.recommended)
    except (ValueError, OSError) as e:
        print(f"erro: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
