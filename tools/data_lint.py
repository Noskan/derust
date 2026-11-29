#!/usr/bin/env python3
"""Confere a coerência dos dados do jogo na saída dos geradores, antes do deploy.

Roda na árvore do servidor (tools/global_server_data.py build) e, com --layer, na camada do
cliente (tools/global_client_data.py build). Acusa o que o jogo só descobriria em campo:

  item-missing   um índice de item usado no BaseMob, BaseSummon, npc, LevelItem.txt,
                 InitItem.csv ou MobMerc.txt sem item no itemlist.csv: o TMSrv cria um item vazio
                 ou um rosto sem EF_CLASS;
  npcgen-name    um Leader/Follower do NPCGener.txt sem arquivo em npc/: o ReadMob falha e o grupo
                 não nasce;
  language       uma mensagem `_NN_*` ou `_SN_*` de server/tmsrv/core/Language.h que falta no Language.txt,
                 vazia ou com outro nome no índice: o jogador vê o texto errado ou nada;
  itemlist-sync  um item com nome diferente (ou que só existe de um lado) entre o itemlist.csv do
                 servidor e o ItemList.bin da camada do cliente: o cliente mostra outro item;
  quest-subjects uma linha de UI/QuestSubjects*.txt da camada fora do formato do TMProject (o
                 LoadMsgText3 exige `szTemp[10] == ' '`), que deixava a lista vazia e derrubava o
                 cliente no Mestre Grifo;
  extraitem      um ExtraItem.bin na camada fora do tamanho de registro do 7662 (o cliente o
                 ignora; o do Global tirava o rosto dos personagens).

Cada falha tem uma chave (`<check> <chave>`). As conhecidas ficam em tools/data_lint_known.txt,
uma por linha, com o motivo depois de `#`. A saída é 1 quando aparece falha fora dessa lista e
avisa das conhecidas que não acontecem mais (para tirá-las da lista).

Uso: python3 tools/data_lint.py <árvore do servidor> [--layer <camada do cliente>]
       [--known tools/data_lint_known.txt]
     python3 tools/data_lint.py selftest
"""

import argparse
import re
import struct
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import w2_bin_csv as W  # noqa: E402

KNOWN = ROOT / "tools" / "data_lint_known.txt"
LANGUAGE_H = ROOT / "server" / "tmsrv" / "core" / "Language.h"
SIZEOF_STRUCT_MOB = 1024
EQUIP_OFF, CARRY_OFF = 140, 268  # STRUCT_MOB (server/common/ProtocolLayoutCheck.cpp)
MAX_EQUIP, MAX_CARRY = 16, 64
BASE_CLASSES = ("TK", "FM", "BM", "HT")


def server_items(tree):
    """{índice: nome} do itemlist.csv como o servidor o lê (BASE_ReadItemListFile)."""
    common = tree / "Common"
    effects, _ = W.read_effect_names(common / "ItemEffect.h")
    items = W.server_read_itemlist((common / "itemlist.csv").read_bytes(), effects)
    return {i: W.item_record(rec)[0] for i, rec in items.items() if W.item_record(rec)[0]}


def mob_items(path):
    """Os sIndex não nulos do Equip e do Carry de um arquivo de mob, com o lugar."""
    raw = path.read_bytes()[:SIZEOF_STRUCT_MOB].ljust(SIZEOF_STRUCT_MOB, b"\0")
    for name, off, count in (("Equip", EQUIP_OFF, MAX_EQUIP), ("Carry", CARRY_OFF, MAX_CARRY)):
        for slot in range(count):
            (index,) = struct.unpack_from("<h", raw, off + slot * 8)
            if index:
                yield f"{name}[{slot}]", index


def check_items(tree, items):
    tm, db, common = tree / "TMSRV" / "Run", tree / "DBSRV" / "Run", tree / "Common"
    out = []

    def need(source, index, where):
        if index != 0 and index not in items:
            out.append(("item-missing", f"{source}:{index}", f"{source} {where}: item {index} não está no itemlist.csv"))

    mobs = [(f"BaseMob/{c}", db / "BaseMob" / c) for c in BASE_CLASSES]
    for sub in ("BaseSummon", "npc"):
        mobs += [(f"{sub}/{p.name}", p) for p in sorted((tm / sub).iterdir()) if p.is_file()]
    for source, path in mobs:
        for where, index in mob_items(path):
            need(source, index, where)

    for n, line in enumerate((tm / "LevelItem.txt").read_bytes().split(b"\n"), 1):
        parts = line.split()
        if parts and not parts[0].startswith(b"#") and len(parts) >= 4 and parts[3].lstrip(b"-").isdigit():
            need("LevelItem.txt", int(parts[3]), f"linha {n}")

    for n, line in enumerate((common / "InitItem.csv").read_bytes().split(b"\n"), 1):
        first = line.split(b",")[0].strip()
        if first.isdigit():
            need("InitItem.csv", int(first), f"linha {n}")

    merc = common / "Settings" / "MobMerc.txt"
    if merc.exists():
        name = "?"
        for n, line in enumerate(merc.read_bytes().split(b"\n"), 1):
            m = re.match(rb"\s*MobName:\s*(\S+)", line)
            if m:
                name = m.group(1).decode("latin-1")
            m = re.match(rb"\s*Item_\d+:\s*(-?\d+)", line)
            if m:
                need("MobMerc.txt", int(m.group(1)), f"{name}, linha {n}")
    return out


def check_npcgen(tree):
    tm = tree / "TMSRV" / "Run"
    names = {p.name for p in (tm / "npc").iterdir() if p.is_file()}
    out, seen = [], set()
    for n, line in enumerate((tm / "NPCGener.txt").read_bytes().split(b"\n"), 1):
        m = re.match(rb"\s*(Leader|Follower):\s*(\S+)", line)
        if not m:
            continue
        name = m.group(2).decode("latin-1")
        if name not in names and name not in seen:
            seen.add(name)
            out.append(("npcgen-name", name, f"NPCGener.txt linha {n}: {m.group(1).decode()} {name} sem arquivo em npc/"))
    return out


def language_defines():
    text = LANGUAGE_H.read_text(encoding="latin-1")
    return {name: int(num) for name, num in re.findall(r"^\s*#define\s+(_[NS]N_\w+)\s+(\d+)", text, re.M)}


def check_language(tree):
    """Como o BASE_InitializeMessage: `índice nome texto`, um por linha."""
    lines = {}
    for line in (tree / "TMSRV" / "Run" / "Language.txt").read_bytes().split(b"\n"):
        m = re.match(rb"\s*(\d+)\s+(\S+)\s*(.*?)\r?$", line)
        if m:
            lines[int(m.group(1))] = (m.group(2).decode("latin-1"), m.group(3).strip())
    out = []
    for name, index in sorted(language_defines().items(), key=lambda kv: kv[1]):
        got = lines.get(index)
        if got is None:
            out.append(("language", name, f"Language.txt sem o índice {index} ({name})"))
        elif got[0] != name:
            out.append(("language", name, f"Language.txt índice {index}: {got[0]}, o código usa {name}"))
        elif not got[1]:
            out.append(("language", name, f"Language.txt índice {index} ({name}) sem texto"))
    return out


def check_layer(layer, items):
    out = []
    raw, _ = W.read_table(layer / "ItemList.bin", W.ITEM_FMT, W.MAX_ITEMLIST, "ItemList.bin")
    client = {i: W.item_record(r)[0] for i, r in enumerate(raw) if W.item_record(r)[0]}
    for index in sorted(set(client) | set(items)):
        a, b = items.get(index), client.get(index)
        if a != b:
            show = lambda v: v.decode("latin-1") if v else "(sem item)"
            out.append(("itemlist-sync", str(index), f"item {index}: servidor {show(a)}, cliente {show(b)}"))

    for path in sorted((layer / "UI").glob("QuestSubjects*.txt")):
        for n, line in enumerate(path.read_bytes().splitlines(), 1):
            # TMScene::LoadMsgText3/LoadMsgText4: `LLL CCCCCC texto`, o texto depois de szTemp[10].
            if line.strip() and line[10:11] != b" ":
                out.append(("quest-subjects", f"{path.name}:{n}",
                            f"{path.name} linha {n}: sem espaço em szTemp[10] ({line[:24]!r})"))

    rec = W.ITEM_FMT.size + 2
    for path in layer.iterdir():
        if path.name.lower() == "extraitem.bin" and path.stat().st_size % rec:
            out.append(("extraitem", path.name, f"{path.name}: {path.stat().st_size} bytes, não é múltiplo de {rec}"))
    return out


def read_known(path):
    known = {}
    if path.exists():
        for line in path.read_text(encoding="utf-8").splitlines():
            body = line.split("#", 1)[0].strip()
            if body:
                check, key = body.split(None, 1)
                known[(check, key.strip())] = line.split("#", 1)[1].strip() if "#" in line else ""
    return known


def lint(tree, layer=None, known_path=KNOWN):
    tree = Path(tree)
    items = server_items(tree)
    found = check_items(tree, items) + check_npcgen(tree) + check_language(tree)
    if layer is not None:
        found += check_layer(Path(layer), items)
    known = read_known(known_path)
    new = [f for f in found if (f[0], f[1]) not in known]
    hits = {(f[0], f[1]) for f in found}
    stale = [k for k in known if k not in hits and (layer is not None or k[0] in ("item-missing", "npcgen-name", "language"))]
    return found, new, stale


def report(tree, layer, known_path):
    found, new, stale = lint(tree, layer, known_path)
    for check, key, msg in new:
        print(f"::error::data_lint {check} {key}: {msg}")
    for check, key in stale:
        print(f"::warning::data_lint {check} {key}: não acontece mais; tire de {Path(known_path).name}")
    print(f"data_lint: {len(found)} falha(s), {len(found) - len(new)} conhecida(s), {len(new)} nova(s)"
          + (f", {len(stale)} conhecida(s) que não acontecem mais" if stale else ""))
    return 1 if new else 0


def selftest():
    """Monta a árvore e a camada de data/ e planta uma falha de cada tipo em cópias."""
    import global_client_data
    import global_server_data
    import contextlib
    import io
    failures = 0

    def check(cond, msg):
        nonlocal failures
        print(("ok    " if cond else "FALHA ") + msg)
        failures += not cond

    data = ROOT / "data"
    with tempfile.TemporaryDirectory(prefix="data_lint_") as tmp:
        tmp = Path(tmp)
        tree, layer = tmp / "tree", tmp / "layer"
        with contextlib.redirect_stdout(io.StringIO()):
            global_server_data.build(data / "w2pp", data / "global", tree, ["127.0.0.1"], no_binaries=True, user="derust")
            global_client_data.build(data / "global", layer, "http://127.0.0.1/serv00.htm", "127.0.0.1",
                                     "Global", "Recomend")
        empty = tmp / "empty.txt"
        empty.write_text("")
        found, new, _ = lint(tree, layer, empty)
        check(sorted({f[0] for f in found}) == sorted({f[0] for f in new}), "sem lista de conhecidas, toda falha é nova")
        _, new_known, stale = lint(tree, layer)
        check(not new_known, f"os dados de data/ passam com {KNOWN.name} ({len(new_known)} nova(s))")
        check(not stale, f"nenhuma conhecida sobrando em {KNOWN.name} ({stale})")
        base = {(f[0], f[1]) for f in found}

        tm = tree / "TMSRV" / "Run"
        missing = next(i for i in range(W.MAX_ITEMLIST - 1, 0, -1) if i not in server_items(tree))
        mob = bytearray((tm / "npc" / "Porco").read_bytes())
        struct.pack_into("<h", mob, CARRY_OFF + 63 * 8, missing)
        (tm / "npc" / "Porco").write_bytes(bytes(mob))
        gen = (tm / "NPCGener.txt").read_bytes()
        (tm / "NPCGener.txt").write_bytes(gen + b"#\t[9999]\n\tLeader:\tNaoExisteTeste\n")
        lang = (tm / "Language.txt").read_bytes()
        idx = language_defines()["_NN_Get_Skill_Point"]
        (tm / "Language.txt").write_bytes(re.sub(rb"(?m)^%d\s+_NN_Get_Skill_Point.*$" % idx, b"", lang))
        csv = (tree / "Common" / "itemlist.csv").read_bytes()
        (tree / "Common" / "itemlist.csv").write_bytes(re.sub(rb"(?m)^400,Healing_Potion\(S\)", b"400,Pocao_Trocada", csv))
        qs = sorted((layer / "UI").glob("QuestSubjects*.txt"))[0]
        qs.write_bytes(qs.read_bytes() + b"123\tquebrada\r\n")
        (layer / "ExtraItem.bin").write_bytes(b"\0" * (W.ITEM_FMT.size + 3))

        found, _, _ = lint(tree, layer, empty)
        got = {(f[0], f[1]) for f in found} - base
        for want in (("item-missing", f"npc/Porco:{missing}"), ("npcgen-name", "NaoExisteTeste"),
                     ("language", "_NN_Get_Skill_Point"), ("itemlist-sync", "400"), ("extraitem", "ExtraItem.bin")):
            check(want in got, f"acusa {want[0]} {want[1]}")
        check(any(k[0] == "quest-subjects" and k[1].startswith(qs.name) for k in got), f"acusa quest-subjects em {qs.name}")
    print("selftest:", "ok" if not failures else f"{failures} falha(s)")
    return 1 if failures else 0


def main():
    if sys.argv[1:2] == ["selftest"]:
        return selftest()
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("tree", help="árvore do servidor (tools/global_server_data.py build)")
    ap.add_argument("--layer", help="camada do cliente (tools/global_client_data.py build)")
    ap.add_argument("--known", default=str(KNOWN), help="falhas conhecidas (padrão: %(default)s)")
    args = ap.parse_args()
    return report(Path(args.tree), Path(args.layer) if args.layer else None, Path(args.known))


if __name__ == "__main__":
    sys.exit(main())
