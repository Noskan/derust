#!/usr/bin/env python3
"""Monta a árvore de dados do servidor Linux a partir de uma instalação W2PP e do WYD Global.

Combina as definições de mundo de uma distribuição W2PP (BaseMob, BaseSummon, npc, NPCGener.txt,
Settings, gameconfig.txt, Language.txt, LevelItem.txt, InitItem.csv) com as tabelas e mapas do
WYD Global (ItemList.bin, SkillData.bin, HeightMap.dat, AttributeMap.dat, Lang/PT/strdef.bin).

Não lê nem copia contas (account/), personagens (char/), listas administrativas (Admin.txt,
Mac.txt), logs de terceiros nem binários (.exe/.dll) da origem; apenas os arquivos estáticos de
dados do jogo indicados explicitamente.

Uso:
  python3 tools/global_server_data.py build <servidor_w2pp> <wyd_global> <destino>
                                            --ip <ip> [--extra-ip <ip> ...]
                                            [--bin <dir> | --no-binaries] [--user <usuário>]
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


def build(w2pp_dir, global_dir, dest_dir, ips, bin_dir=None, no_binaries=False, user=None):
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
        bins = Path(bin_dir).resolve() if bin_dir else ROOT / "build/linux"
        for exe, sub, run in (("DBSrv", "server/dbsrv", db), ("TMSrv", "server/tmsrv", tm)):
            src_bin = next((p for p in (bins / exe, bins / sub / exe) if p.is_file()), None)
            if not src_bin:
                raise ValueError(f"não achei {exe} em {bins} (use --bin ou --no-binaries)")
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
    print(
        f"Ajustes aplicados: {fixed_dots} nome(s) sem ponto em NPCGener.txt, "
        f"{len(removed_items)} ID(s) de item ausente removidos de slots, "
        f"{fixed_lvl} linha(s) corrigida(s) e {dropped_lvl} filtrada(s) de LevelItem.txt"
        + (f", DropItem desabilitado em gameconfig.txt ({fixed_drop_cfg} ocorrência)" if fixed_drop_cfg else "")
    )
    print("Unidades systemd:", ", ".join(u.name for u in units))
    return 0


def make_synthetic_mob_816(name, *, clan=1, merchant=2, guild=7, cls=3, rsv=0x102, quest=9,
                           coin=123456, exp=5000000009, level=150000, ac=12, dmg=34,
                           str_v=10, int_v=20, dex_v=30, con_v=40, maxmp=0,
                           equip0=200, equip1=1, carry0=999, learned=0x11223344,
                           magic=300, regenhp=15, regenmp=300, resist=(10, 20, 30, 40),
                           dir_cc=False):
    b = bytearray(SIZEOF_MOB_816)
    enc_name = name.encode("latin-1")[:15]
    b[0:len(enc_name)] = enc_name
    b[16] = clan
    b[17] = merchant
    struct.pack_into("<H", b, 18, guild)
    b[20] = cls
    struct.pack_into("<H", b, 22, rsv)
    b[24] = quest
    struct.pack_into("<i", b, 28, coin)
    struct.pack_into("<q", b, 32, exp)
    for score_off in (44, 92):
        struct.pack_into("<iii", b, score_off, level, ac, dmg)
        b[score_off + 14] = 0xCC if dir_cc else 2
        b[score_off + 15] = 0xCC if dir_cc else 3
        struct.pack_into("<iiii", b, score_off + 16, 100, maxmp, 100, maxmp)
        struct.pack_into("<4h", b, score_off + 32, str_v, int_v, dex_v, con_v)
    struct.pack_into("<h", b, 140, equip0)
    struct.pack_into("<h", b, 148, equip1)
    struct.pack_into("<h", b, 268, carry0)
    struct.pack_into("<I", b, 780, learned)
    struct.pack_into("<I", b, 784, magic)
    struct.pack_into("<HH", b, 802, regenhp, regenmp)
    b[806:810] = bytes(resist)
    return bytes(b)


def selftest():
    failures = []

    def check(ok, what):
        if not ok:
            failures.append(what)

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        w2pp = root / "w2pp"
        glob = root / "global"
        dst = root / "out"

        # Mini árvore W2PP sintética (com arquivos sensíveis falsos que NÃO podem vazar para dst).
        for sub in ("DBSrv/run/BaseMob", "DBSrv/run/account/A", "DBSrv/run/char/H", "DBSrv/run/Log",
                    "TMSrv/run/BaseSummon", "TMSrv/run/npc", "Common/Settings"):
            (w2pp / sub).mkdir(parents=True, exist_ok=True)
        for cls_idx, cls in enumerate(BASE_CLASSES):
            (w2pp / "DBSrv/run/BaseMob" / cls).write_bytes(
                make_synthetic_mob_816(cls, cls=cls_idx, coin=100 + cls_idx, carry0=999, dir_cc=True)
            )
        (w2pp / "DBSrv/run/account/A/TESTE").write_bytes(b"SENSITIVE_ACCOUNT")
        (w2pp / "DBSrv/run/char/H/HEROI").write_bytes(b"SENSITIVE_CHAR")
        (w2pp / "DBSrv/run/Admin.txt").write_bytes(b"SENSITIVE_ADMIN")
        (w2pp / "DBSrv/run/Mac.txt").write_bytes(b"SENSITIVE_MAC")
        (w2pp / "DBSrv/run/Log/old.txt").write_bytes(b"SENSITIVE_LOG")

        (w2pp / "TMSrv/run/BaseSummon/Dragao_Menor").write_bytes(
            make_synthetic_mob_816("Dragao", equip0=999, equip1=999, carry0=1)
        )
        (w2pp / "TMSrv/run/npc/Chefe_Treina").write_bytes(
            make_synthetic_mob_816("Chefe_Treina", maxmp=9000, equip0=999, equip1=999, carry0=1)
        )
        (w2pp / "TMSrv/run/npc/Balmus").write_bytes(
            make_synthetic_mob_816("Balmus", merchant=6) + b"\x00" * (SIZEOF_MOB_1296 - SIZEOF_MOB_816)
        )
        for npc_name, merchant in (("Coveiro", 42), ("Patrulha__", 42), ("Treinador1", 100), ("Jardineiro", 7)):
            quest_npc = bytearray(make_synthetic_mob_816(npc_name, clan=6, merchant=merchant))
            struct.pack_into("<h", quest_npc, 140, 60)            # Equip[0]: rosto
            quest_npc[142:148] = bytes([43, 1, 86, 1, 100, 0])    # ... com EF_GRADE0 = 0
            (w2pp / "TMSrv/run/npc" / npc_name).write_bytes(quest_npc)
        carbuncle = bytearray(make_synthetic_mob_816("Carbuncle_Wind", clan=6, merchant=120))
        carbuncle[796:800] = b"\xff" * 4                         # ShortSkill vazio, como na W2PP
        (w2pp / "TMSrv/run/npc/Carbuncle_Wind").write_bytes(carbuncle)
        (w2pp / "TMSrv/run/npc/Tauron").write_bytes(
            make_synthetic_mob_816("Tauron", clan=1, merchant=0, ac=100, dmg=50, dex_v=400, exp=42000)
        )
        (w2pp / "TMSrv/run/npc/Dragao_de_Cobre").write_bytes(
            make_synthetic_mob_816("Dragao_de_Cobre", clan=2, merchant=0, ac=50, dmg=50)
        )
        (w2pp / "TMSrv/run/npc/KalintzAmald").write_bytes(
            make_synthetic_mob_816("KalintzAmald", clan=1, merchant=0, ac=2000, dmg=1)
        )
        (w2pp / "TMSrv/run/NPCGener.new.txt").write_bytes(
            b"\xef\xbb\xbf#\t[   0]\r\n\tLeader:\tChefe_Treina.\r\n\tFollower:\tChefe_Treina.\r\n"
        )
        (w2pp / "TMSrv/run/LevelItem.txt").write_bytes(
            b"#\r\n"
            b"1 10 0 1 0\r\n"
            b"2 10 0 999 0\r\n"
            b"0 1 119 1195 43 3 2 20 Manoplas de Ana\r\n"
            b"0 2 99 1183 43 3 60 3 20 Calca de Douradas\r\n"
            b"2 1 104 1466 43 3 2 20 3 20 Armadura de Osso\r\n"
        )
        (w2pp / "TMSrv/run/InitItem.csv").write_bytes(b"1,0\r\n")
        (w2pp / "TMSrv/run/Language.txt").write_bytes(b"1\tOla\r\n")
        (w2pp / "TMSrv/run/gameconfig.txt").write_bytes(
            b"Drop Item Event Settings:\r\n   partydif 250    DropItem 1   PotionDelay 100\r\n"
        )
        (w2pp / "Common/Settings/SancRate.txt").write_bytes(b"PO 0 100\r\n\xc3\x82mago 0 50\r\n")

        # Mini instalação Global sintética.
        (glob / "Env").mkdir(parents=True)
        (glob / "Lang/PT").mkdir(parents=True)
        g_items = [[b""] + [0] * 51 for _ in range(W.G_MAX_ITEMLIST)]
        g_items[1][0] = b"Espada"
        g_items[1][1] = 1
        for idx, nm in ((1183, b"CalcaDourada"), (1201, b"ManoplaAna"), (1465, b"OssoMystic")):
            g_items[idx][0] = nm
            g_items[idx][1] = 1
        g_body = b"".join(W.G_ITEM_FMT.pack(*r) for r in g_items)
        (glob / "ItemList.bin").write_bytes(W.xor(g_body, 0x5A) + struct.pack("<i", 0x4823))

        g_extra = struct.pack("<h", 2) + W.G_ITEM_FMT.pack(*([b"Armadura", 2] + [0] * 50))
        (glob / "extraitem.bin").write_bytes(g_extra)

        g_spells = [[0] * 12 + [b"", b""] + [0] * 10 for _ in range(W.MAX_SPELL_LIST)]
        g_spells[1][0] = 10
        g_spells[1][14 + 8] = 2
        s_body = b"".join(W.G_SPELL_FMT.pack(*r) for r in g_spells)
        (glob / "SkillData.bin").write_bytes(W.xor(s_body, 0x5A) + struct.pack("<i", 0x29))

        (glob / "HeightMap.dat").write_bytes(b"\x01" * HEIGHTMAP_SIZE)
        (glob / "Env/AttributeMap.dat").write_bytes(b"\x02" * (ATTRIBUTE_MAP_SIZE + 4))
        (glob / "Lang/PT/strdef.bin").write_bytes(b"ok\x00" + b"\x00" * (GC.STRDEF_SIZE - 3))

        rc = build(w2pp, glob, dst, ["127.0.1.1"], no_binaries=True)
        check(rc == 0, f"build retornou {rc}")

        tk = (dst / "DBSRV/Run/BaseMob/TK").read_bytes()
        check(len(tk) == SIZEOF_MOB_1024, "BaseMob/TK tamanho 1024")
        check(tk[21] == 0x02, "Rsv mascarado para uint8")
        check(struct.unpack_from("<H", tk, 22)[0] == 9, "Quest em offset 22")
        check(struct.unpack_from("<i", tk, 24)[0] == 100, "Coin em offset 24")
        check(struct.unpack_from("<q", tk, 32)[0] == 5000000009, "Exp em offset 32")
        check(struct.unpack_from("<h", tk, 44)[0] == 32767, "Level truncado para int16")
        check(tk[44 + 14] == 0 and tk[44 + 15] == 0, "padding 0xCC limpo")
        check(struct.unpack_from("<h", tk, 140)[0] == 0, "BaseMob: Equip[0] ausente zerado")
        check(struct.unpack_from("<h", tk, 148)[0] == 1, "BaseMob: Equip[1] valido preservado")
        check(struct.unpack_from("<h", tk, 268)[0] == 0, "BaseMob: Carry[0] ausente zerado")
        check(struct.unpack_from("<I", tk, 780)[0] == 0x11223344 and struct.unpack_from("<I", tk, 784)[0] == 0,
              "LearnedSkill[0..1]")
        check(tk[801:808] == bytes([255, 15, 255, 10, 20, 30, 40]), "Magic/Regen/Resist em 801..807")

        npc = (dst / "TMSRV/Run/npc/Chefe_Treina").read_bytes()
        check(len(npc) == SIZEOF_MOB_1024, "npc 1024B")
        check(struct.unpack_from("<h", npc, 140)[0] == 999, "npc: Equip[0] preservado como rosto")
        check(struct.unpack_from("<h", npc, 148)[0] == 0, "npc: Equip[1] ausente zerado")
        check(struct.unpack_from("<h", npc, 268)[0] == 1, "npc: Carry[0] valido preservado")
        check(struct.unpack_from("<i", npc, 44 + 20)[0] == 9000, "npc: MaxMp preservado")
        check(len((dst / "TMSRV/Run/npc/Balmus").read_bytes()) == SIZEOF_MOB_1024, "npc 1296B -> 1024B")
        check((dst / "TMSRV/Run/npc/Coveiro").read_bytes()[17] == 100, "npc: Coveiro com Merchant 100 (QUEST_COVEIRO)")
        patrulha = (dst / "TMSRV/Run/npc/Patrulha__").read_bytes()
        check(patrulha[17] == 100 and patrulha[146:148] == bytes([100, 15]), "npc: Patrulha__ vira MOLARGARGULA (100, grau 15)")
        check((dst / "TMSRV/Run/npc/Treinador1").read_bytes()[17] == 36, "npc: Treinador1 com Merchant 36 (TREINADORNEWBIE1)")
        check((dst / "TMSRV/Run/npc/Carbuncle_Wind").read_bytes()[796:800] == bytes([41, 43, 44, 45]),
              "npc: Carbuncle_Wind com os quatro buffs da Foema")
        tauron = (dst / "TMSRV/Run/npc/Tauron").read_bytes()
        check(struct.unpack_from("<q", tauron, 32)[0] == 4900, "npc: Tauron Exp corrigida")
        for off in NPC_SCORE_OFFS:
            check(struct.unpack_from("<ii", tauron, off + 4) == (2500, 1450)
                  and struct.unpack_from("<h", tauron, off + 36)[0] == 100,
                  f"npc: Tauron score em {off} corrigido")
        tauron_copy = bytearray(tauron)
        check(not fix_npc_stats("Tauron", tauron_copy) and tauron_copy == tauron,
              "npc: fix_npc_stats ignora atributos diferentes do esperado")
        cobre = (dst / "TMSRV/Run/npc/Dragao_de_Cobre").read_bytes()
        for off in NPC_SCORE_OFFS:
            check(struct.unpack_from("<ii", cobre, off + 4) == (2200, 900),
                  f"npc: Dragao_de_Cobre score em {off} corrigido")
        kalintz = (dst / "TMSRV/Run/npc/KalintzAmald").read_bytes()
        for off in NPC_SCORE_OFFS:
            check(struct.unpack_from("<i", kalintz, off + 8)[0] == 600,
                  f"npc: KalintzAmald dano em {off} corrigido")
        lang = (dst / "TMSRV/Run/Language.txt").read_bytes()
        check(lang.startswith(b"1\tOla\n") and "534 _SN_CARBUNCLEMSG\t%s, que".encode("cp1252") in lang,
              "Language.txt: mantém o original e acrescenta as mensagens que faltam")
        check(complete_language(lang)[1] == [], "Language.txt: não repete mensagens que já existem")
        check((dst / "TMSRV/Run/npc/Jardineiro").read_bytes()[17] == 7, "npc: Merchant diferente do esperado não muda")
        check((dst / "TMSRV/Run/npc/Balmus").read_bytes()[17] == 6, "npc: Merchant fora da lista preservado")
        check((dst / "TMSRV/Run/BaseSummon/Dragao_menor").is_file(), "alias Dragao_menor criado")

        npcgen_out = (dst / "TMSRV/Run/NPCGener.txt").read_bytes()
        check(b"\r" not in npcgen_out and not npcgen_out.startswith(b"\xef\xbb\xbf"), "NPCGener LF sem BOM")
        check(b"Chefe_Treina." not in npcgen_out and b"Leader:\tChefe_Treina\n" in npcgen_out, "ponto final removido")

        lvl_out = (dst / "TMSRV/Run/LevelItem.txt").read_bytes()
        check(b"1 10 0 1 0" in lvl_out and b"999" not in lvl_out, "LevelItem filtrado pelo ItemList")
        check(b"0 1 119 1201 43 3 2 20" in lvl_out, "LevelItem: Manoplas de Ana 1195->1201")
        check(b"0 2 99 1183 43 3 60 6 3 20" in lvl_out, "LevelItem: Calca Douradas 60 3 20->60 6 3 20")
        check(b"2 1 104 1465 43 3 2 20" in lvl_out, "LevelItem: Armadura de Osso 1466->1465")
        check(fix_level_item(lvl_out)[1] == 0, "fix_level_item idempotente")
        gc_out = (dst / "TMSRV/Run/gameconfig.txt").read_bytes()
        check(b"\r" not in gc_out, "gameconfig sem CR")
        check(b"DropItem 0" in gc_out and b"DropItem 1" not in gc_out, "gameconfig com DropItem 0")
        check(fix_gameconfig(gc_out)[1] == 0, "fix_gameconfig idempotente")
        check(b"\xc3\x82mago 0 50" in (dst / "Common/Settings/SancRate.txt").read_bytes(), "SancRate preserva Amago")
        check(b"2,Armadura," in (dst / "Common/itemlist.csv").read_bytes(),
              "extraitem aplicado em Common/itemlist.csv")
        check((dst / "TMSRV/Run/AttributeMap.dat").stat().st_size == ATTRIBUTE_MAP_SIZE, "AttributeMap 1 MB")
        check((dst / "TMSRV/Run/heightmap.dat").stat().st_size == HEIGHTMAP_SIZE, "heightmap 16 MB")
        check((dst / "DBSRV/Run/UI/strdef.bin").stat().st_size == GC.STRDEF_SIZE + 4, "strdef com soma")

        check(not (dst / "DBSRV/Run/account/A/TESTE").exists(), "não copia account/")
        check(not (dst / "DBSRV/Run/char/H/HEROI").exists(), "não copia char/")
        check((dst / "DBSRV/Run/Admin.txt").stat().st_size == 0, "Admin.txt zerado")
        check((dst / "DBSRV/Run/Mac.txt").stat().st_size == 0, "Mac.txt zerado")
        check(not (dst / "DBSRV/Run/Log/old.txt").exists(), "não copia Log/")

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
    b.add_argument("--no-binaries", action="store_true", help="não copia DBSrv/TMSrv")
    b.add_argument("--user", help="usuário para as unidades do systemd")
    sub.add_parser("selftest", help="confere a conversão e o isolamento com dados sintéticos")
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
        )
    except (ValueError, OSError, W.FormatError) as e:
        print(f"erro: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
