#!/usr/bin/env python3
"""Monta a árvore de dados do servidor Linux a partir de uma instalação W2PP e do WYD Global.

Combina as definições de mundo de uma distribuição W2PP (BaseMob, BaseSummon, npc, NPCGener.txt,
Settings, gameconfig.txt, Language.txt, LevelItem.txt, InitItem.csv) com as tabelas e mapas do
WYD Global (ItemList.bin, SkillData.bin, HeightMap.dat, AttributeMap.dat, Lang/PT/strdef.bin).

Não lê nem copia contas (account/), personagens (char/), listas administrativas (Admin.txt,
Mac.txt), logs de terceiros nem binários (.exe/.dll) da origem; apenas os arquivos estáticos de
dados do jogo indicados explicitamente.

No fim, o tools/data_lint.py confere a árvore (itens, nomes do NPCGener.txt, Language.txt): uma
falha fora de tools/data_lint_known.txt recusa o build.

Uso:
  python3 tools/global_server_data.py build <servidor_w2pp> <wyd_global> <destino>
                                            --ip <ip> [--extra-ip <ip> ...]
                                            [--bin <dir> | --no-binaries] [--dbsrv <bin>] [--tmsrv <bin>] [--user <usuário>]
  python3 tools/global_server_data.py selftest
"""

import argparse
import getpass
import os
import re
import shutil
import struct
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import data_lint                 # noqa: E402
import global_client_data as GC  # noqa: E402
import linux_deploy as LD        # noqa: E402
import w2_bin_csv as W           # noqa: E402

ROOT = Path(__file__).resolve().parent.parent

SIZEOF_MOB_816 = 816
SIZEOF_MOB_1024 = 1024
SIZEOF_MOB_1296 = 1296
SIZEOF_SCORE_7662 = 48

BASE_CLASSES = ("TK", "FM", "BM", "HT")
SETTINGS_FILES = ("SancRate.txt", "QuestsRate.txt", "CompRate.txt", "MobMerc.txt", "CastleQuest.txt")
MAX_SERVERGROUP = 10
HEIGHTMAP_SIZE = 4096 * 4096
ATTRIBUTE_MAP_SIZE = 1024 * 1024


def normalize_lf_bytes(raw):
    """Remove BOM UTF-8 e normaliza CRLF/CR para LF (leitores Linux comparam \\n)."""
    if raw.startswith(b"\xef\xbb\xbf"):
        raw = raw[3:]
    return raw.replace(b"\r\n", b"\n").replace(b"\r", b"\n")


def copy_text_lf(src, dst):
    dst.parent.mkdir(parents=True, exist_ok=True)
    dst.write_bytes(normalize_lf_bytes(src.read_bytes()))


def require_ci(base, rel, what):
    p = LD.find_case_insensitive(base, rel)
    if p is None:
        raise ValueError(f"{what} não encontrado em {base} ({rel})")
    return p


def load_valid_global_items(global_dir):
    """Retorna os índices 1..6499 preenchidos no ItemList do Global após aplicar extraitem.bin."""
    itemlist_path = require_ci(global_dir, "ItemList.bin", "ItemList.bin")
    items, _ = W.read_table(itemlist_path, W.G_ITEM_FMT, W.G_MAX_ITEMLIST, "ItemList.bin")
    extra = GC.find_ci(global_dir, "extraitem.bin")
    if extra:
        W.apply_extra(items, extra, rec=W.G_ITEM_FMT)
    valid = set()
    for idx in range(1, W.MAX_ITEMLIST):
        rec = items[idx]
        if rec[0].rstrip(b"\0") or rec[1] != 0:
            valid.add(idx)
    return valid


# NPCs cujo MOB.Merchant (e, nas Patrulhas, o grau EF_GRADE0 do Equip[0]) a distribuição W2PP traz
# diferente do que o _MSG_Quest reconhece; com o valor errado o clique não faz nada ou cai na quest
# de outro NPC (2026-11-29, docs/DADOS_GLOBAL.md). nome: (Merchant esperado, Merchant novo, grau novo).
# Só troca quando o Merchant do arquivo é o esperado.
#   - Coveiro, Jardineiro, Guarda (QUEST_ELFOS, grau 4), Chefe_de_Treino (TREINADORNEWBIE4, grau 16)
#     e Sobrevivente (grau 22): 42 no lugar de 100; o grau já é o da quest.
#   - Patrulhas: 42 e grau 0 (cópia do Coveiro), mas cada uma fica ao lado de uma área de quest do
#     Submundo (as do ClearAreaQuest): Patrulha_ no Kaizen (grau 2), Patrulha nas Hidras (3) e
#     Patrulha__ na Gárgula (MOLARGARGULA, 15). A Guarda faz o mesmo nos Elfos.
#   - Treinador1, 2 e 3: 100 sem grau caíam no QUEST_COVEIRO; são as etapas 1 a 3 da quest de
#     novato (TREINADORNEWBIE1..3: Merchant 36, 40 e 41). Seguem imunes pelo clã 6.
#   - Mestre_Haby: 42 no lugar de 31 (MESTREHAB, reset de atributos com safiras).
NPC_MERCHANT_FIX = {
    "Coveiro": (42, 100, None),
    "Jardineiro": (42, 100, None),
    "Guarda": (42, 100, None),
    "Chefe_de_Treino": (42, 100, None),
    "Sobrevivente": (42, 100, None),
    "Patrulha_": (42, 100, 2),
    "Patrulha": (42, 100, 3),
    "Patrulha__": (42, 100, 15),
    "Treinador1": (100, 36, None),
    "Treinador2": (100, 40, None),
    "Treinador3": (100, 41, None),
    "Mestre_Haby": (42, 31, None),
}
NPC_MERCHANT_OFF = 17
NPC_EQUIP0_EFFECTS_OFF = 140 + 2  # Equip[0].stEffect[0..2] (cEffect, cValue)
EF_GRADE0 = 100


def fix_npc_merchant(name, mob):
    """Aplica NPC_MERCHANT_FIX ao NPC (layout de 1024 bytes). Devolve se mudou algo."""
    fix = NPC_MERCHANT_FIX.get(name)
    if fix is None or mob[NPC_MERCHANT_OFF] != fix[0]:
        return False
    old, merchant, grade = fix
    if grade is not None:
        slots = [NPC_EQUIP0_EFFECTS_OFF + 2 * k for k in range(3) if mob[NPC_EQUIP0_EFFECTS_OFF + 2 * k] == EF_GRADE0]
        if not slots:
            raise ValueError(f"npc/{name}: sem EF_GRADE0 no Equip[0] para o grau {grade}")
        mob[slots[0] + 1] = grade
    mob[NPC_MERCHANT_OFF] = merchant
    return True


# Buffs dos NPCs que os dão pelo ShortSkill (o _MSG_Quest aplica cada um que não for 255). O
# Carbuncle_Wind da distribuição W2PP vem com os quatro em 255 e não dava nada (2026-11-29); nem ela
# nem o Global registram o conjunto, então ele dá as quatro skills de suporte da Foema: Haste (41),
# Magic Shield (43), Magic Weapon (44) e Skill Amplify (45). Só troca quando os quatro são 255.
NPC_SHORTSKILL_FIX = {
    "Carbuncle_Wind": (41, 43, 44, 45),
}
NPC_SHORTSKILL_OFF = 796


def fix_npc_shortskill(name, mob):
    """Aplica NPC_SHORTSKILL_FIX ao NPC (layout de 1024 bytes). Devolve se mudou algo."""
    skills = NPC_SHORTSKILL_FIX.get(name)
    if skills is None or mob[NPC_SHORTSKILL_OFF:NPC_SHORTSKILL_OFF + 4] != b"\xff" * 4:
        return False
    mob[NPC_SHORTSKILL_OFF:NPC_SHORTSKILL_OFF + 4] = bytes(skills)
    return True


# Mobs da distribuição W2PP com atributos editados/quebrados (dano 50 ou 1 vira 1 de dano em
# qualquer jogador com Ac >= 200; Tauron também veio com Ac 100, Dex 400 e Exp 42000, ~8x os
# outros Taurons do Deserto). Só altera quando os valores do arquivo batem com os esperados.
NPC_STATS_FIX = {
    "Tauron": (
        {"ac": 100, "dmg": 50, "dex": 400, "exp": 42000},
        {"ac": 2500, "dmg": 1450, "dex": 100, "exp": 4900},
    ),
    "Dragao_de_Cobre": (
        {"ac": 50, "dmg": 50},
        {"ac": 2200, "dmg": 900},
    ),
    "KalintzAmald": (
        {"dmg": 1},
        {"dmg": 600},
    ),
    # Fora da curva dos vizinhos de nível na varredura de monstros (tests/scenario/sw_monsters.cpp;
    # decisão de 2026-11-30): o valor novo é a mediana dos 12 tipos de nível mais perto, sem os
    # guardas, os chefes, a torre e as Viragos da guerra, que ficam como estão. O Simio_Inf não é de
    # área com EXP alta de propósito (é um só, a cada 8 min, em 2250,3887, com o HP de um Símio).
    "Simio_Inf": ({"exp": 119000}, {"exp": 4510}),
    "Serpent_Gigante": ({"exp": 0}, {"exp": 125}),
    "Aranha_Venenosa": ({"exp": 478}, {"exp": 3100}),
    "NainTroll": ({"exp": 192}, {"exp": 1910}),
    "NainTrollChief": ({"exp": 225}, {"exp": 1910}),
    "PerBerserker": ({"exp": 393}, {"exp": 5000}),
    "PerBerserker_": ({"exp": 393}, {"exp": 5000}),
    "PerValkyrie": ({"exp": 393}, {"exp": 5000}),
    "PerValkyrie_": ({"exp": 393}, {"exp": 5000}),
    "PreKalintz_H_": ({"exp": 393}, {"exp": 5000}),
    "PreKalintz_M": ({"exp": 393}, {"exp": 5000}),
    "PreKalintz_W": ({"exp": 393}, {"exp": 5000}),
    "EntAmald": ({"dmg": 200}, {"dmg": 1280}),
}
NPC_EXP_OFF = 32
NPC_SCORE_OFFS = (44, 92)  # BaseScore, CurrentScore
NPC_SCORE_FIELDS = {
    "ac": (4, "<i"),
    "dmg": (8, "<i"),
    "dex": (36, "<h"),
}


def fix_npc_stats(name, mob):
    """Aplica NPC_STATS_FIX ao NPC (layout de 1024 bytes). Devolve se mudou algo."""
    fix = NPC_STATS_FIX.get(name)
    if fix is None:
        return False
    expected, replacement = fix
    for field, want in expected.items():
        if field == "exp":
            got = struct.unpack_from("<q", mob, NPC_EXP_OFF)[0]
        else:
            rel_off, fmt = NPC_SCORE_FIELDS[field]
            got = struct.unpack_from(fmt, mob, NPC_SCORE_OFFS[0] + rel_off)[0]
        if got != want:
            return False

    for field, val in replacement.items():
        if field == "exp":
            struct.pack_into("<q", mob, NPC_EXP_OFF, val)
        else:
            rel_off, fmt = NPC_SCORE_FIELDS[field]
            for score_off in NPC_SCORE_OFFS:
                struct.pack_into(fmt, mob, score_off + rel_off, val)
    return True


# Mensagens que o TMSrv usa (server/tmsrv/core/Language.h) e que o Language.txt da distribuição W2PP
# não tem: ela termina no 532, e o servidor mandava o texto vazio (o balão do Carbuncle_Wind saía em
# branco). A conversão acrescenta só os índices que faltam. CP1252, como o resto do arquivo.
LANGUAGE_MISSING = {
    533: ("_DN_REMAINDONATE", "Você possui %d pontos de doação."),
    534: ("_SN_CARBUNCLEMSG", "%s, que os ventos te protejam!"),
    535: ("_NN_GUILDCREATECLAN", "Escolha um reino antes de criar uma guilda."),
    536: ("_SS_BASEWORKILLTOWER", "%s, da guilda %s, destruiu a torre."),
    537: ("_NN_ENCAMPMENTBORN", "Você renasceu no acampamento."),
}


def complete_language(raw_lf):
    """Acrescenta ao Language.txt (já em LF) as mensagens de LANGUAGE_MISSING que faltam."""
    have = set()
    for line in raw_lf.split(b"\n"):
        m = re.match(rb"\s*(\d+)\s+\S+\t", line)
        if m:
            have.add(int(m.group(1)))
    added = [i for i in sorted(LANGUAGE_MISSING) if i not in have]
    out = raw_lf if not raw_lf or raw_lf.endswith(b"\n") else raw_lf + b"\n"
    for i in added:
        name, text = LANGUAGE_MISSING[i]
        out += f"{i} {name}\t{text}\n".encode("cp1252")
    return out, added


def convert_mob_to_1024(raw, label, valid_items, preserve_face, removed_items=None):
    """Converte STRUCT_MOB legado (816B ou 1296B com cauda zerada) para 1024B e saneia itens."""
    if len(raw) == SIZEOF_MOB_1024:
        out = bytearray(raw)
    else:
        if len(raw) == SIZEOF_MOB_1296:
            if raw[SIZEOF_MOB_816:] != b"\x00" * (SIZEOF_MOB_1296 - SIZEOF_MOB_816):
                raise ValueError(f"{label}: arquivo de 1296B tem dados além do byte 816")
            b = raw[:SIZEOF_MOB_816]
        elif len(raw) == SIZEOF_MOB_816:
            b = raw
        else:
            raise ValueError(f"{label}: tamanho inesperado {len(raw)} bytes (esperado 816, 1024 ou 1296)")

        out = bytearray(SIZEOF_MOB_1024)
        out[0:16] = b[0:16]     # MobName
        out[16] = b[16]         # Clan
        out[17] = b[17]         # Merchant
        out[18:20] = b[18:20]   # Guild
        out[20] = b[20]         # Class

        rsv_old = struct.unpack_from("<H", b, 22)[0]
        out[21] = rsv_old & 0xFF
        struct.pack_into("<H", out, 22, b[24])  # Quest (uint8 -> uint16)

        coin = struct.unpack_from("<i", b, 28)[0]
        struct.pack_into("<i", out, 24, coin)

        out[32:40] = b[32:40]   # Exp
        out[40:44] = b[40:44]   # HomeTownX, HomeTownY

        # BaseScore (44) e CurrentScore (92): int32 Level -> int16 Level; limpa padding 0xCC do MSVC.
        for score_off in (44, 92):
            lvl = struct.unpack_from("<i", b, score_off)[0]
            lvl = max(-32768, min(32767, lvl))
            struct.pack_into("<h", out, score_off, lvl)
            out[score_off + 4:score_off + 14] = b[score_off + 4:score_off + 14]
            out[score_off + 14] = 0 if b[score_off + 14] == 0xCC else b[score_off + 14]
            out[score_off + 15] = 0 if b[score_off + 15] == 0xCC else b[score_off + 15]
            out[score_off + 16:score_off + SIZEOF_SCORE_7662] = b[score_off + 16:score_off + SIZEOF_SCORE_7662]

        out[140:268] = b[140:268]   # Equip[16]
        out[268:780] = b[268:780]   # Carry[64]

        out[780:784] = b[780:784]   # LearnedSkill[0]
        magic_old = struct.unpack_from("<I", b, 784)[0]
        out[788:801] = b[788:801]   # ScoreBonus..GuildLevel
        out[801] = min(255, magic_old)
        out[802] = min(255, struct.unpack_from("<H", b, 802)[0])  # RegenHP
        out[803] = min(255, struct.unpack_from("<H", b, 804)[0])  # RegenMP
        out[804:808] = b[806:810]   # Resist[4]

    start_slot = 1 if preserve_face else 0
    for slot in range(start_slot, 80):
        off = 140 + slot * 8
        sidx = struct.unpack_from("<h", out, off)[0]
        if sidx != 0 and sidx not in valid_items:
            out[off:off + 8] = b"\x00" * 8
            if removed_items is not None:
                removed_items.setdefault(sidx, []).append((label, slot))

    return bytes(out)


def strip_npcgener_trailing_dots(raw_lf, npc_names):
    """Remove ponto final de nomes Win32 em Leader:/Follower: quando o arquivo sem ponto existir em npc/."""
    fixed = 0
    out_lines = []
    line_rx = re.compile(rb"^(\s*(?:Leader|Follower):\s*)(\S+)(.*)$")
    for line in raw_lf.split(b"\n"):
        m = line_rx.match(line)
        if m:
            name_bytes = m.group(2)
            name = name_bytes.decode("latin-1")
            if name.endswith(".") and name[:-1] in npc_names and name not in npc_names:
                line = m.group(1) + name[:-1].encode("latin-1") + m.group(3)
                fixed += 1
        out_lines.append(line)
    return b"\n".join(out_lines), fixed


# Pontos de rota do NPCGener.txt da W2PP em parede (varredura do mapa, tests/scenario/sw_map.cpp;
# decisão de 2026-11-30): {gerador: ((campo, valor no arquivo, valor novo), ...)}. O gerador é o
# `#\t[N]` do bloco. O Caveira_Lanc tem o DestY cortado (378 no lugar do 3788 do resto do bloco);
# os outros vão para a casa andável mais perto com a área do alcance inteira andável. Só troca
# quando o arquivo tem o valor esperado.
NPCGEN_ROUTE_FIX = {
    4: (("DestX", "2239", "2238"),),            # Zakum_Lord: o centro do trono é parede
    1606: (("DestX", "2239", "2238"),),         # Zakum_Imp: idem
    1849: (("DestY", "378", "3788"),),          # Caveira_Lanc: DestY cortado
    3320: (("Segment1Y", "1678", "1683"), ("Segment2Y", "1678", "1683")),  # Manticora
    4020: (("DestX", "3653", "3655"),),         # Mulher_Kalintz
}


def fix_npcgener_routes(raw_lf):
    """Aplica NPCGEN_ROUTE_FIX. Devolve (texto, [(gerador, campo, antes, depois)])."""
    applied = []
    out_lines = []
    gen = None
    header_rx = re.compile(rb"^#\s*\[\s*(\d+)\]")
    field_rx = re.compile(rb"^(\s*)(\w+)(:\s*)(\S+)(.*)$")
    for line in raw_lf.split(b"\n"):
        h = header_rx.match(line)
        if h:
            gen = int(h.group(1))
        m = field_rx.match(line)
        if m and gen in NPCGEN_ROUTE_FIX:
            field, value = m.group(2).decode("latin-1"), m.group(4).decode("latin-1")
            for f, expected, new in NPCGEN_ROUTE_FIX[gen]:
                if field == f and value == expected:
                    line = m.group(1) + m.group(2) + m.group(3) + new.encode("latin-1") + m.group(5)
                    applied.append((gen, f, expected, new))
        out_lines.append(line)
    return b"\n".join(out_lines), applied


# Defeitos de dados no LevelItem.txt da distribuição W2PP (2026-11-29):
#   - TK nível 120 (lvl 119): ID 1195 (peito) repetido no lugar de 1201 (Manoplas de Anã).
#   - TK MG nível 100 (lvl 99): falta o valor 6 após EF_MAGIC (60) na Calça de Douradas.
#   - BM nível 105 (lvl 104): ID 1466 (Arcane) no lugar de 1465 (Bone_Spirit_Breastplate Mystic).
LEVEL_ITEM_FIXES = (
    (re.compile(rb"^(\s*0\s+[123]\s+119\s+)1195(\b.*)$"), rb"\g<1>1201\g<2>"),
    (re.compile(rb"^(\s*0\s+2\s+99\s+1183\s+43\s+3\s+60\s+)3(\s+20\b.*)$"), rb"\g<1>6 3\g<2>"),
    (re.compile(rb"^(\s*2\s+[123]\s+104\s+)1466(\b.*)$"), rb"\g<1>1465\g<2>"),
)


def fix_level_item(raw_lf):
    """Corrige IDs/efeitos quebrados no LevelItem.txt da W2PP. Devolve (bytes, qtd_corrigida)."""
    fixed = 0
    out_lines = []
    for line in raw_lf.split(b"\n"):
        updated = line
        for rx, repl in LEVEL_ITEM_FIXES:
            new_line, n = rx.subn(repl, updated, count=1)
            if n:
                updated = new_line
                fixed += 1
                break
        out_lines.append(updated)
    return b"\n".join(out_lines), fixed


def filter_level_item(raw_lf, valid_items):
    """Remove de LevelItem.txt linhas que referenciem índice de item ausente no ItemList do Global."""
    kept = []
    dropped = 0
    for line in raw_lf.split(b"\n"):
        s = line.strip()
        if s and not s.startswith(b"#"):
            parts = s.split()
            if len(parts) >= 4 and parts[3].isdigit():
                idx = int(parts[3])
                if idx != 0 and idx not in valid_items:
                    dropped += 1
                    continue
        kept.append(line)
    return b"\n".join(kept), dropped


DROP_ITEM_RX = re.compile(rb"\bDropItem([ \t]+)1\b")


def fix_gameconfig(raw_lf: bytes) -> tuple[bytes, int]:
    """Desabilita o drop manual de itens no chão (`DropItem 0`) no gameconfig.txt."""
    return DROP_ITEM_RX.subn(rb"DropItem\g<1>0", raw_lf)


def build(w2pp_dir, global_dir, dest_dir, ips, bin_dir=None, no_binaries=False, user=None, dbsrv_bin=None, tmsrv_bin=None):
    w2pp = Path(w2pp_dir)
    glob = Path(global_dir)
    dst = Path(dest_dir)

    if not w2pp.is_dir():
        raise ValueError(f"diretório do servidor W2PP inexistente: {w2pp}")
    if not glob.is_dir() or LD.find_case_insensitive(glob, "ItemList.bin") is None:
        raise ValueError(f"{glob} não parece uma instalação do WYD Global (falta ItemList.bin)")
    if dst.exists() and any(dst.iterdir()):
        raise ValueError(f"{dst} já existe e não está vazia")
    dst_res = dst.resolve()
    if dst_res.is_relative_to(w2pp.resolve()) or dst_res.is_relative_to(glob.resolve()):
        raise ValueError("a saída não pode ficar dentro das pastas de origem")
    if not ips:
        raise ValueError("informe ao menos um endereço IP em --ip")

    # Valida entradas antes de criar a árvore de destino.
    hmap_src = require_ci(glob, "HeightMap.dat", "HeightMap.dat")
    if hmap_src.stat().st_size != HEIGHTMAP_SIZE:
        raise ValueError(f"{hmap_src}: tamanho {hmap_src.stat().st_size} diferente de {HEIGHTMAP_SIZE}")
    attr_src = require_ci(glob, "Env/AttributeMap.dat", "Env/AttributeMap.dat")
    attr_bytes = attr_src.read_bytes()
    if len(attr_bytes) < ATTRIBUTE_MAP_SIZE:
        raise ValueError(f"{attr_src}: tamanho {len(attr_bytes)} menor que {ATTRIBUTE_MAP_SIZE}")
    strdef_src = require_ci(glob, "Lang/PT/strdef.bin", "Lang/PT/strdef.bin")
    basemob_srcs = {cls: require_ci(w2pp, f"DBSrv/run/BaseMob/{cls}", f"BaseMob/{cls}") for cls in BASE_CLASSES}
    basesummon_dir = require_ci(w2pp, "TMSrv/run/BaseSummon", "TMSrv/run/BaseSummon")
    npc_dir = require_ci(w2pp, "TMSrv/run/npc", "TMSrv/run/npc")

    for base, subs in LD.WRITE_DIRS.items():
        for s in [""] + subs:
            (dst / base / s).mkdir(parents=True, exist_ok=True)

    common = dst / "Common"
    db = dst / "DBSRV/Run"
    tm = dst / "TMSRV/Run"

    if not no_binaries:
        for exe, sub, run in (("DBSrv", "server/dbsrv", db), ("TMSrv", "server/tmsrv", tm)):
            try:
                src_bin = LD.resolve_server_binary(
                    exe, sub, bin_dir=bin_dir, explicit=(dbsrv_bin if exe == "DBSrv" else tmsrv_bin)
                )
            except FileNotFoundError as e:
                raise ValueError(str(e)) from e
            shutil.copy2(src_bin, run / exe)
            os.chmod(run / exe, 0o755)

    # Endereços de rede
    ip_list = list(dict.fromkeys(ips))[:MAX_SERVERGROUP]
    (common / "serverlist.txt").write_text(
        "".join(f"{g} 0 {ip}\n{g} 1 {ip}\n" for g, ip in enumerate(ip_list)),
        encoding="ascii",
    )
    (tm / "localip.txt").write_text(ip_list[0] + "\n", encoding="ascii")

    # Tabelas ItemList e SkillData do Global -> CSV do servidor + ItemEffect.h
    effects_h = ROOT / "server/common/ItemEffect.h"
    shutil.copy2(effects_h, common / "ItemEffect.h")
    shutil.copy2(effects_h, tm / "ItemEffect.h")

    itemlist_bin = require_ci(glob, "ItemList.bin", "ItemList.bin")
    extra_bin = GC.find_ci(glob, "extraitem.bin")
    W.convert_itemlist(itemlist_bin, common / "itemlist.csv", extra=extra_bin, effects_path=effects_h, quiet=True)
    skilldata_bin = require_ci(glob, "SkillData.bin", "SkillData.bin")
    W.convert_skills(skilldata_bin, common / "SkillData.csv", quiet=True)
    valid_items = load_valid_global_items(glob)

    # Mapas e UI/strdef.bin
    shutil.copy2(hmap_src, tm / "heightmap.dat")
    attr_1m = attr_bytes[:ATTRIBUTE_MAP_SIZE]
    (db / "AttributeMap.dat").write_bytes(attr_1m)
    (tm / "AttributeMap.dat").write_bytes(attr_1m)

    strdef_bin = GC.strdef_for_client(strdef_src.read_bytes())
    for run_dir in (db, tm):
        (run_dir / "UI").mkdir(exist_ok=True)
        (run_dir / "UI/strdef.bin").write_bytes(strdef_bin)

    # BaseMob, BaseSummon e npc (816B/1296B -> 1024B + filtragem de itens ausentes no Global)
    removed_items = {}
    (db / "BaseMob").mkdir(exist_ok=True)
    for cls, src_path in basemob_srcs.items():
        (db / "BaseMob" / cls).write_bytes(
            convert_mob_to_1024(src_path.read_bytes(), f"BaseMob/{cls}", valid_items, False, removed_items)
        )

    (tm / "BaseSummon").mkdir(exist_ok=True)
    summon_count = 0
    for p in sorted(basesummon_dir.iterdir()):
        if not p.is_file():
            continue
        conv = convert_mob_to_1024(p.read_bytes(), f"BaseSummon/{p.name}", valid_items, True, removed_items)
        (tm / "BaseSummon" / p.name).write_bytes(conv)
        if p.name == "Dragao_Menor":
            (tm / "BaseSummon/Dragao_menor").write_bytes(conv)
        summon_count += 1

    (tm / "npc").mkdir(exist_ok=True)
    npc_names = set()
    npc_1296 = []
    merchant_fixed = []
    shortskill_fixed = []
    stats_fixed = []
    for p in sorted(npc_dir.iterdir()):
        if not p.is_file():
            continue
        raw = p.read_bytes()
        if len(raw) == SIZEOF_MOB_1296:
            npc_1296.append(p.name)
        mob = bytearray(convert_mob_to_1024(raw, f"npc/{p.name}", valid_items, True, removed_items))
        if fix_npc_merchant(p.name, mob):
            merchant_fixed.append(p.name)
        if fix_npc_shortskill(p.name, mob):
            shortskill_fixed.append(p.name)
        if fix_npc_stats(p.name, mob):
            stats_fixed.append(p.name)
        (tm / "npc" / p.name).write_bytes(mob)
        npc_names.add(p.name)

    # NPCGener.new.txt (preferido) ou NPCGener.txt -> TMSRV/Run/NPCGener.txt
    npcgen_src = LD.find_case_insensitive(w2pp, "TMSrv/run/NPCGener.new.txt") or require_ci(
        w2pp, "TMSrv/run/NPCGener.txt", "NPCGener.txt"
    )
    npcgen_lf, fixed_dots = strip_npcgener_trailing_dots(normalize_lf_bytes(npcgen_src.read_bytes()), npc_names)
    npcgen_lf, route_fixed = fix_npcgener_routes(npcgen_lf)
    (tm / "NPCGener.txt").write_bytes(npcgen_lf)

    # LevelItem.txt, InitItem.csv, Language.txt, gameconfig.txt e Settings/
    lvl_src = LD.find_case_insensitive(w2pp, "TMSrv/run/LevelItem.txt")
    dropped_lvl = 0
    fixed_lvl = 0
    if lvl_src:
        lvl_fixed, fixed_lvl = fix_level_item(normalize_lf_bytes(lvl_src.read_bytes()))
        lvl_bytes, dropped_lvl = filter_level_item(lvl_fixed, valid_items)
        (tm / "LevelItem.txt").write_bytes(lvl_bytes)
    else:
        (tm / "LevelItem.txt").write_bytes(b"")

    init_item = LD.find_case_insensitive(w2pp, "TMSrv/run/InitItem.csv")
    if init_item:
        copy_text_lf(init_item, common / "InitItem.csv")
    else:
        (common / "InitItem.csv").write_bytes(b"")

    lang_src = LD.find_case_insensitive(w2pp, "TMSrv/run/Language.txt")
    lang_bytes, lang_added = complete_language(normalize_lf_bytes(lang_src.read_bytes()) if lang_src else b"")
    (tm / "Language.txt").write_bytes(lang_bytes)
    if lang_added:
        print(f"Language.txt: mensagens acrescentadas: {', '.join(map(str, lang_added))}")

    gameconfig = LD.find_case_insensitive(w2pp, "TMSrv/run/gameconfig.txt")
    fixed_drop_cfg = 0
    if gameconfig:
        gc_bytes, fixed_drop_cfg = fix_gameconfig(normalize_lf_bytes(gameconfig.read_bytes()))
        (tm / "gameconfig.txt").write_bytes(gc_bytes)

    for cfg in SETTINGS_FILES:
        found = LD.find_case_insensitive(w2pp, f"Common/Settings/{cfg}")
        if found:
            copy_text_lf(found, common / "Settings" / cfg)
        else:
            (common / "Settings" / cfg).write_bytes(b"")

    # Arquivos locais de operação limpos (sem dados de terceiros)
    (db / "Config.txt").write_text("Sapphire 8\nLastCapsule 0\n", encoding="ascii")
    for empty_path in (common / "Guilds.txt", common / "GuildInfo", db / "Admin.txt", db / "Mac.txt"):
        empty_path.write_bytes(b"")

    units = LD.write_units(dst, user or getpass.getuser())

    # Confere que nenhum arquivo existente difere da caixa esperada pelo código C++.
    wrong = [
        (rel, LD.find_case_insensitive(dst, rel))
        for rel in sorted(LD.expected_files())
        if not (dst / rel).exists() and LD.find_case_insensitive(dst, rel) is not None
    ]
    if wrong:
        details = ", ".join(f"{rel} (existe {f.relative_to(dst).as_posix()})" for rel, f in wrong)
        raise ValueError(f"arquivos com caixa divergente na saída: {details}")

    # A coerência dos dados (tools/data_lint.py) antes de a árvore ir para o deploy: uma falha fora
    # de tools/data_lint_known.txt recusa a árvore.
    lint_found, lint_new, _ = data_lint.lint(dst)
    if lint_new:
        details = "; ".join(f"{c} {k}: {m}" for c, k, m in lint_new[:10])
        raise ValueError(f"tools/data_lint.py: {len(lint_new)} falha(s) nova(s) nos dados: {details}")

    print(
        f"Árvore montada em {dst}: 4 BaseMob, {summon_count} BaseSummon, {len(npc_names)} npc "
        f"(1296B: {len(npc_1296)}), {len(valid_items)} itens no ItemList"
    )
    if merchant_fixed:
        print(f"NPCs com Merchant/grau corrigido para o _MSG_Quest: {', '.join(merchant_fixed)}")
    if shortskill_fixed:
        print(f"NPCs com buffs (ShortSkill) preenchidos: {', '.join(shortskill_fixed)}")
    if stats_fixed:
        print(f"NPCs com atributos corrigidos: {', '.join(stats_fixed)}")
    if route_fixed:
        print("Rotas do NPCGener corrigidas: " + ", ".join(f"[{g}] {f} {a}->{b}" for g, f, a, b in route_fixed))
    print(
        f"Ajustes aplicados: {fixed_dots} nome(s) sem ponto em NPCGener.txt, "
        f"{len(removed_items)} ID(s) de item ausente removidos de slots, "
        f"{fixed_lvl} linha(s) corrigida(s) e {dropped_lvl} filtrada(s) de LevelItem.txt"
        + (f", DropItem desabilitado em gameconfig.txt ({fixed_drop_cfg} ocorrência)" if fixed_drop_cfg else "")
    )
    print("Unidades systemd:", ", ".join(u.name for u in units))
    print(f"data_lint: {len(lint_found)} falha(s), todas conhecidas (tools/data_lint_known.txt)")
    return 0


DATA = ROOT / "data"


def selftest():
    """Monta a árvore a partir de data/ (os dados reais, docs/TESTES.md) e confere cada conversão e
    correção contra o arquivo de origem. Os casos que os dados não têm (nível acima de 32767, rosto
    ausente do ItemList, BOM, Merchant fora do esperado) saem de registros reais alterados, e o
    isolamento é conferido com marcadores plantados numa cópia da origem."""
    failures = []

    def check(ok, what):
        if not ok:
            failures.append(what)

    src_w2pp, src_glob = DATA / "w2pp", DATA / "global"
    npc_src = src_w2pp / "TMSrv/run/npc"
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        w2pp = root / "w2pp"
        dst = root / "out"
        # Cópia da W2PP com o que uma distribuição traz ao lado dos dados e não pode vazar.
        shutil.copytree(src_w2pp, w2pp)
        markers = {"DBSrv/run/account/A/TESTE": b"conta", "DBSrv/run/char/H/HEROI": b"personagem",
                   "DBSrv/run/Admin.txt": b"admin", "DBSrv/run/Mac.txt": b"mac", "DBSrv/run/Log/old.txt": b"log"}
        for rel, body in markers.items():
            (w2pp / rel).parent.mkdir(parents=True, exist_ok=True)
            (w2pp / rel).write_bytes(b"marcador de " + body)

        rc = build(w2pp, src_glob, dst, ["127.0.1.1"], no_binaries=True)
        check(rc == 0, f"build retornou {rc}")
        valid = load_valid_global_items(src_glob)

        # BaseMob (816 bytes na W2PP) -> 1024, campo a campo.
        for cls in BASE_CLASSES:
            b = (src_w2pp / "DBSrv/run/BaseMob" / cls).read_bytes()
            o = (dst / "DBSRV/Run/BaseMob" / cls).read_bytes()
            check(len(b) == SIZEOF_MOB_816 and len(o) == SIZEOF_MOB_1024, f"BaseMob/{cls}: 816 -> 1024")
            check(o[:21] == b[:21], f"BaseMob/{cls}: nome, clã, Merchant, guilda e classe")
            check(o[21] == struct.unpack_from("<H", b, 22)[0] & 0xFF, f"BaseMob/{cls}: Rsv em uint8")
            check(struct.unpack_from("<H", o, 22)[0] == b[24], f"BaseMob/{cls}: Quest em 22")
            check(o[24:28] == b[28:32] and o[32:44] == b[32:44], f"BaseMob/{cls}: Coin, Exp e cidade")
            for off in NPC_SCORE_OFFS:
                check(struct.unpack_from("<h", o, off)[0] == struct.unpack_from("<i", b, off)[0],
                      f"BaseMob/{cls}: Level em int16 ({off})")
                check(b[off + 14:off + 16] == b"\xcc\xcc" and o[off + 14:off + 16] == b"\0\0",
                      f"BaseMob/{cls}: padding 0xCC do MSVC limpo ({off})")
                check(o[off + 16:off + SIZEOF_SCORE_7662] == b[off + 16:off + SIZEOF_SCORE_7662],
                      f"BaseMob/{cls}: Hp/Mp e atributos ({off})")
            check(o[140:780] == b[140:780], f"BaseMob/{cls}: Equip e Carry (todos no ItemList)")
            check(o[780:784] == b[780:784] and o[788:801] == b[788:801], f"BaseMob/{cls}: LearnedSkill e bônus")
            want = bytes([min(255, struct.unpack_from("<I", b, 784)[0]), min(255, struct.unpack_from("<H", b, 802)[0]),
                          min(255, struct.unpack_from("<H", b, 804)[0])]) + b[806:810]
            check(o[801:808] == want, f"BaseMob/{cls}: Magic, Regen e Resist em 801..807")

        # Casos que os dados não têm, num BaseMob real alterado.
        tk = bytearray((src_w2pp / "DBSrv/run/BaseMob/TK").read_bytes())
        struct.pack_into("<i", tk, 44, 150000)
        struct.pack_into("<h", tk, 140, 5572)     # um índice que o ItemList do Global não tem
        conv = convert_mob_to_1024(bytes(tk), "TK alterado", valid, False)
        check(struct.unpack_from("<h", conv, 44)[0] == 32767, "Level acima de int16 truncado")
        check(struct.unpack_from("<h", conv, 140)[0] == 0, "BaseMob: rosto fora do ItemList zerado")
        conv = convert_mob_to_1024(bytes(tk), "npc alterado", valid, True)
        check(struct.unpack_from("<h", conv, 140)[0] == 5572, "npc: rosto preservado mesmo fora do ItemList")

        # npc: 1296 bytes, itens fora do ItemList, rostos e cada correção da conversão.
        for name in ("Balmus", "Bruce", "Empis", "Judith", "Kara"):
            check(len((npc_src / name).read_bytes()) == SIZEOF_MOB_1296
                  and len((dst / "TMSRV/Run/npc" / name).read_bytes()) == SIZEOF_MOB_1024, f"npc/{name}: 1296 -> 1024")
        for name, slot in (("Argus", 16), ("Aki", 48), ("Serva_de_Odin", 4), ("BlackOracle", 1)):
            b, o = (npc_src / name).read_bytes(), (dst / "TMSRV/Run/npc" / name).read_bytes()
            idx = struct.unpack_from("<h", b, 140 + 8 * slot)[0]
            check(idx and idx not in valid and o[140 + 8 * slot:148 + 8 * slot] == b"\0" * 8,
                  f"npc/{name}: item {idx} fora do ItemList tirado da vaga {slot}")
        faces = [n.name for n in npc_src.iterdir() if (dst / "TMSRV/Run/npc" / n.name).read_bytes()[140:142]
                 != n.read_bytes()[140:142]]
        check(not faces, f"npc: rosto preservado em todos ({faces[:3]})")

        npc = lambda name: (dst / "TMSRV/Run/npc" / name).read_bytes()
        for name, (old, merchant, grade) in NPC_MERCHANT_FIX.items():
            check((npc_src / name).read_bytes()[NPC_MERCHANT_OFF] == old and npc(name)[NPC_MERCHANT_OFF] == merchant,
                  f"npc/{name}: Merchant {old} -> {merchant}")
        check(npc("Patrulha__")[146:148] == bytes([EF_GRADE0, 15]), "npc/Patrulha__: grau 15 (MOLARGARGULA)")
        check(npc("Balmus")[NPC_MERCHANT_OFF] == 6, "npc/Balmus: Merchant fora da lista preservado")
        cov = bytearray(npc("Coveiro"))
        cov[NPC_MERCHANT_OFF] = 7
        check(not fix_npc_merchant("Coveiro", cov) and cov[NPC_MERCHANT_OFF] == 7,
              "fix_npc_merchant: Merchant diferente do esperado não muda")
        check(npc("Carbuncle_Wind")[796:800] == bytes(NPC_SHORTSKILL_FIX["Carbuncle_Wind"]),
              "npc/Carbuncle_Wind: os quatro buffs da Foema")
        for name, (_, repl) in NPC_STATS_FIX.items():
            o = npc(name)
            got = {"exp": struct.unpack_from("<q", o, NPC_EXP_OFF)[0]}
            for field, (rel, fmt) in NPC_SCORE_FIELDS.items():
                vals = {struct.unpack_from(fmt, o, off + rel)[0] for off in NPC_SCORE_OFFS}
                got[field] = vals.pop() if len(vals) == 1 else None
            check(all(got[k] == v for k, v in repl.items()), f"npc/{name}: atributos corrigidos ({got})")
            check(not fix_npc_stats(name, bytearray(o)), f"npc/{name}: fix_npc_stats idempotente")
        check((dst / "TMSRV/Run/BaseSummon/Dragao_menor").read_bytes()
              == (dst / "TMSRV/Run/BaseSummon/Dragao_Menor").read_bytes(), "BaseSummon: alias Dragao_menor")

        # Textos: LF sem BOM, pontos finais do NPCGener, LevelItem, Language, gameconfig, SancRate.
        npcgen = (dst / "TMSRV/Run/NPCGener.txt").read_bytes()
        check(b"\r" in (src_w2pp / "TMSrv/run/NPCGener.new.txt").read_bytes() and b"\r" not in npcgen,
              "NPCGener: CRLF -> LF")
        for name in ("Cap.Explor", "Chefe_Treina", "Diretor_Treina"):
            check(f"{name}.\n".encode() not in npcgen and f"\t{name}\n".encode() in npcgen,
                  f"NPCGener: ponto final de {name}. removido")
        check(normalize_lf_bytes(b"\xef\xbb\xbf" + npcgen[:64]) == npcgen[:64], "BOM UTF-8 removido")
        expected_fixes = sum(len(v) for v in NPCGEN_ROUTE_FIX.values())
        check(len(fix_npcgener_routes(normalize_lf_bytes((src_w2pp / "TMSrv/run/NPCGener.new.txt").read_bytes()))[1]) == expected_fixes,
              f"NPCGener: as {expected_fixes} rotas em parede batem com o arquivo da W2PP")
        check(not fix_npcgener_routes(npcgen)[1], "NPCGener: fix_npcgener_routes idempotente")
        check(b"\tDestY:\t\t3788\n" in npcgen.split(b"[1849]")[1][:600], "NPCGener: DestY do Caveira_Lanc 378 -> 3788")
        lvl = (dst / "TMSRV/Run/LevelItem.txt").read_bytes()
        check(b" 119 1195 " not in lvl and lvl.count(b" 119 1201 ") == 3, "LevelItem: Manoplas de Anã 1195 -> 1201")
        check(b"0 2 99 1183 43 3 60 6 3 20" in lvl, "LevelItem: Calça de Douradas com o valor 6 do EF_MAGIC")
        check(b" 104 1466 " not in lvl and lvl.count(b" 104 1465 ") == 3, "LevelItem: Armadura de Osso 1466 -> 1465")
        check(fix_level_item(lvl)[1] == 0, "fix_level_item idempotente")
        lang = (dst / "TMSRV/Run/Language.txt").read_bytes()
        orig = normalize_lf_bytes((src_w2pp / "TMSrv/run/Language.txt").read_bytes())
        check(lang.startswith(orig) and all(f"{i} {n}\t".encode() in lang for i, (n, _) in LANGUAGE_MISSING.items()),
              "Language.txt: mantém o original e acrescenta as mensagens que faltam")
        check(complete_language(lang)[1] == [], "Language.txt: não repete mensagens que já existem")
        gc_out = (dst / "TMSRV/Run/gameconfig.txt").read_bytes()
        check(b"DropItem 1" in (src_w2pp / "TMSrv/run/gameconfig.txt").read_bytes()
              and b"DropItem 0" in gc_out and b"DropItem 1" not in gc_out and b"\r" not in gc_out,
              "gameconfig: DropItem 1 -> 0, sem CR")
        check(fix_gameconfig(gc_out)[1] == 0, "fix_gameconfig idempotente")
        check(b"\xc2mago 0 100\n" in (dst / "Common/Settings/SancRate.txt").read_bytes(), "SancRate: Âmago preservado")

        # Tabelas e mapas do Global.
        csv = {l.split(b",", 1)[0]: l for l in (dst / "Common/itemlist.csv").read_bytes().split(b"\n") if l}
        extra = (src_glob / "extraitem.bin").read_bytes()
        idx = struct.unpack_from("<h", extra, 0)[0]
        name = W.G_ITEM_FMT.unpack_from(extra, 2)[0].split(b"\0", 1)[0]
        check(csv.get(str(idx).encode(), b"").split(b",")[1:2] == [name], f"extraitem aplicado ({idx} {name})")
        check(len(csv) == len(valid), f"itemlist.csv com os {len(valid)} itens do Global")
        check((dst / "TMSRV/Run/AttributeMap.dat").read_bytes()
              == (src_glob / "Env/AttributeMap.dat").read_bytes()[:ATTRIBUTE_MAP_SIZE], "AttributeMap 1 MB")
        check((dst / "TMSRV/Run/heightmap.dat").read_bytes() == (src_glob / "HeightMap.dat").read_bytes(), "heightmap")
        check((dst / "DBSRV/Run/UI/strdef.bin").stat().st_size == GC.STRDEF_SIZE + 4, "strdef com soma")

        # Isolamento.
        for rel in ("account/A/TESTE", "char/H/HEROI", "Log/old.txt"):
            check(not (dst / "DBSRV/Run" / rel).exists(), f"não copia {rel}")
        check((dst / "DBSRV/Run/Admin.txt").stat().st_size == 0, "Admin.txt zerado")
        check((dst / "DBSRV/Run/Mac.txt").stat().st_size == 0, "Mac.txt zerado")
        leaked = [str(f) for f in dst.rglob("*") if f.is_file() and b"marcador de " in f.read_bytes()[:16]]
        check(not leaked, f"nenhum marcador na saída ({leaked[:3]})")

    for f in failures:
        print(f"FALHA {f}")
    if failures:
        return 1
    print("global_server_data: selftest OK")
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build", help="monta a árvore do servidor Linux a partir de W2PP + WYD Global")
    b.add_argument("w2pp", help="raiz do servidor W2PP (somente leitura)")
    b.add_argument("glob", help="instalação do WYD Global (somente leitura)")
    b.add_argument("dest", help="diretório de destino, novo ou vazio")
    b.add_argument("--ip", required=True, help="IP principal (localip.txt e grupo 0)")
    b.add_argument("--extra-ip", action="append", default=[], help="IPs adicionais no serverlist.txt")
    b.add_argument("--bin", help="diretório com DBSrv e TMSrv compilados no Linux")
    b.add_argument("--dbsrv", help="binário do DBSrv (sobrepõe --bin e o padrão Rust)")
    b.add_argument("--tmsrv", help="binário do TMSrv (sobrepõe --bin e o padrão Rust)")
    b.add_argument("--no-binaries", action="store_true", help="não copia DBSrv/TMSrv")
    b.add_argument("--user", help="usuário para as unidades do systemd")
    sub.add_parser("selftest", help="confere a conversão e o isolamento com os dados de data/")
    args = ap.parse_args()
    try:
        if args.cmd == "selftest":
            return selftest()
        return build(
            args.w2pp,
            args.glob,
            args.dest,
            [args.ip, *args.extra_ip],
            bin_dir=args.bin,
            no_binaries=args.no_binaries,
            user=args.user,
            dbsrv_bin=args.dbsrv,
            tmsrv_bin=args.tmsrv,
        )
    except (ValueError, OSError, W.FormatError) as e:
        print(f"erro: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
