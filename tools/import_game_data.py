#!/usr/bin/env python3
"""Copia os dados do jogo das instalações originais para `data/`, com o manifest de conferência.

Os testes e o CI usam os dados reais (docs/TESTES.md): as definições de mundo da distribuição W2PP
e as tabelas e mapas do WYD Global. Daqui saem só os arquivos que `tools/global_server_data.py` e
`tools/global_client_data.py` leem, pela lista de permitidos abaixo; contas, personagens, listas
administrativas, logs e binários da origem nunca entram.

  data/w2pp/    os arquivos da distribuição W2PP, nos caminhos dela
  data/global/  os arquivos do WYD Global, nos caminhos da instalação
  data/MANIFEST sha256, tamanho e caminho de cada arquivo, e a origem

Uso:
  python3 tools/import_game_data.py import --w2pp <servidor W2PP> --global <instalação do Global>
  python3 tools/import_game_data.py check      # data/ confere com o MANIFEST (roda no CI)
  python3 tools/import_game_data.py selftest   # a importação de data/ reproduz data/
"""

import argparse
import hashlib
import re
import shutil
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "data"
MANIFEST = "MANIFEST"

# Lista de permitidos: (caminho na origem, padrão do nome do arquivo ou None para o próprio arquivo).
# Os caminhos seguem a caixa que os geradores procuram; a origem é lida sem diferenciar maiúsculas,
# e o arquivo é gravado com o nome que tem na origem.
W2PP_FILES = [
    ("DBSrv/run/BaseMob", r"(TK|FM|BM|HT)"),
    ("TMSrv/run/BaseSummon", r".+"),
    ("TMSrv/run/npc", r".+"),
    ("TMSrv/run/NPCGener.new.txt", None),
    ("TMSrv/run/LevelItem.txt", None),
    ("TMSrv/run/InitItem.csv", None),
    ("TMSrv/run/Language.txt", None),
    ("TMSrv/run/gameconfig.txt", None),
    ("Common/Settings/SancRate.txt", None),
    ("Common/Settings/QuestsRate.txt", None),
    ("Common/Settings/CompRate.txt", None),
    ("Common/Settings/MobMerc.txt", None),
    ("Common/Settings/CastleQuest.txt", None),
]
GLOBAL_FILES = [
    ("ItemList.bin", None),
    ("SkillData.bin", None),
    ("extraitem.bin", None),
    ("HeightMap.dat", None),
    ("cdata.bin", None),
    # As receitas que o painel de composição do cliente oferece (a varredura de composição).
    ("Mixlist.bin", None),
    ("ls_version.nfo", None),
    ("Env/AttributeMap.dat", None),
    ("Env", r"field\d{4}\.(trn|dat)"),
    # Os textos e tabelas de Lang/PT com nome ASCII (o global_client_data.py ignora os outros).
    ("Lang/PT", r"[\x21-\x7e][\x20-\x7e]*"),
]
ORIGINS = {"w2pp": W2PP_FILES, "global": GLOBAL_FILES}


def find_ci(base, rel):
    """Caminho existente sob `base` igual a `rel` sem diferenciar maiúsculas, ou None."""
    cur = Path(base)
    for part in rel.split("/"):
        exact = cur / part
        if exact.exists():
            cur = exact
            continue
        if not cur.is_dir():
            return None
        match = [p for p in cur.iterdir() if p.name.lower() == part.lower()]
        if not match:
            return None
        cur = match[0]
    return cur


def selected(origin_dir, spec):
    """Arquivos da origem que a lista de permitidos `spec` aceita: {caminho relativo: Path}."""
    out = {}
    for rel, pattern in spec:
        found = find_ci(origin_dir, rel)
        if found is None:
            raise SystemExit(f"{origin_dir}: {rel} não encontrado")
        if pattern is None:
            if not found.is_file():
                raise SystemExit(f"{found}: não é um arquivo")
            out[found.relative_to(origin_dir).as_posix()] = found
            continue
        if not found.is_dir():
            raise SystemExit(f"{found}: não é um diretório")
        rx = re.compile(pattern, re.I)
        hits = [p for p in sorted(found.iterdir()) if p.is_file() and rx.fullmatch(p.name)]
        if not hits:
            raise SystemExit(f"{found}: nenhum arquivo com o padrão {pattern}")
        for p in hits:
            out[p.relative_to(origin_dir).as_posix()] = p
    return out


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def manifest_lines(data_dir):
    lines = []
    for origin in ORIGINS:
        base = data_dir / origin
        for p in sorted(base.rglob("*")):
            if p.is_file():
                rel = p.relative_to(data_dir).as_posix()
                lines.append(f"{sha256(p)}  {p.stat().st_size:>9}  {rel}")
    return lines


def read_manifest(data_dir):
    entries = {}
    for line in (data_dir / MANIFEST).read_text(encoding="utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        digest, size, rel = line.split(None, 2)
        entries[rel] = (digest, int(size))
    return entries


def do_import(w2pp, glob, out):
    w2pp, glob, out = Path(w2pp).resolve(), Path(glob).resolve(), Path(out).resolve()
    if not (glob / "ItemList.bin").is_file():
        raise SystemExit(f"{glob} não parece uma instalação do WYD Global (falta ItemList.bin)")
    if find_ci(w2pp, "TMSrv/run/npc") is None:
        raise SystemExit(f"{w2pp} não parece uma distribuição W2PP (falta TMSrv/run/npc)")
    if any(out.is_relative_to(src) for src in (w2pp, glob)):
        raise SystemExit("a saída não pode ficar dentro das origens")
    picks = {"w2pp": selected(w2pp, W2PP_FILES), "global": selected(glob, GLOBAL_FILES)}

    old = read_manifest(out) if (out / MANIFEST).is_file() else {}
    for origin in ORIGINS:
        shutil.rmtree(out / origin, ignore_errors=True)
    for origin, files in picks.items():
        for rel, src in files.items():
            dst = out / origin / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(src, dst)

    version = (out / "global" / "ls_version.nfo").read_text(encoding="latin-1").strip()
    header = [
        "# Dados do jogo usados pelos testes e pelo CI (docs/TESTES.md). Gerado por",
        "# tools/import_game_data.py; confira com `python3 tools/import_game_data.py check`.",
        "# w2pp/: definições de mundo da distribuição W2PP (servidor).",
        f"# global/: tabelas, mapas e textos PT do WYD Global (ls_version.nfo: {version}).",
        "# sha256  tamanho  caminho",
    ]
    lines = manifest_lines(out)
    (out / MANIFEST).write_text("\n".join(header + lines) + "\n", encoding="utf-8")

    new = read_manifest(out)
    added = sorted(set(new) - set(old))
    removed = sorted(set(old) - set(new))
    changed = sorted(k for k in set(new) & set(old) if new[k] != old[k])
    total = sum(size for _, size in new.values())
    print(f"{out}: {len(new)} arquivos, {total / 1e6:.1f} MB "
          f"(w2pp {len(picks['w2pp'])}, global {len(picks['global'])}; Global versão {version})")
    if old:
        print(f"em relação ao MANIFEST anterior: {len(added)} novos, {len(removed)} removidos, {len(changed)} mudaram")
        for tag, items in (("+", added), ("-", removed), ("~", changed)):
            for rel in items[:50]:
                print(f"  {tag} {rel}")
    return 0


def check(data_dir):
    """Os problemas de data/ contra o MANIFEST (arquivo faltando, a mais ou com outro conteúdo).
    Lista vazia: confere. Usado também pelos testes que montam a árvore a partir de data/."""
    data_dir = Path(data_dir)
    if not (data_dir / MANIFEST).is_file():
        return [f"{data_dir / MANIFEST} não existe"]
    want = read_manifest(data_dir)
    have = {}
    for origin in ORIGINS:
        for p in sorted((data_dir / origin).rglob("*")):
            if p.is_file():
                have[p.relative_to(data_dir).as_posix()] = p
    bad = []
    for rel in sorted(set(want) - set(have)):
        bad.append(f"falta {rel}")
    for rel in sorted(set(have) - set(want)):
        bad.append(f"fora do MANIFEST: {rel}")
    for rel in sorted(set(want) & set(have)):
        digest, size = want[rel]
        p = have[rel]
        if p.stat().st_size != size or sha256(p) != digest:
            bad.append(f"conteúdo diferente do MANIFEST: {rel}")
    return bad


def do_check(data_dir):
    data_dir = Path(data_dir)
    bad = check(data_dir)
    for line in bad:
        print(line)
    if (data_dir / MANIFEST).is_file():
        print(f"{data_dir}: {len(read_manifest(data_dir))} arquivos no MANIFEST, {len(bad)} problema(s)")
    return 1 if bad else 0


def selftest():
    """A importação a partir de data/ (como se fossem as originais) reproduz data/, e a lista de
    permitidos deixa de fora o que não é dado de jogo."""
    failures = []

    def check(cond, msg):
        print(("ok    " if cond else "FALHA ") + msg)
        if not cond:
            failures.append(msg)

    if do_check(DATA) != 0:
        return 1
    with tempfile.TemporaryDirectory(prefix="import_game_data_") as tmp:
        tmp = Path(tmp)
        w2pp, glob = tmp / "w2pp", tmp / "global"
        shutil.copytree(DATA / "w2pp", w2pp)
        shutil.copytree(DATA / "global", glob)
        # O que uma distribuição de verdade traz ao lado dos dados e não pode entrar. Os conteúdos
        # são marcadores, não dados de jogo.
        outsiders = ["DBSrv/run/account/D/DERUST", "DBSrv/run/char/D/DERUST", "DBSrv/run/admin.txt",
                     "DBSrv/run/Mac.txt", "TMSrv/run/Log/TM_01_01_2026.txt", "TMSrv/run/TMSrv.exe",
                     "Common/Guilds.txt", "Common/ImportUser/DERUST"]
        for rel in outsiders:
            (w2pp / rel).parent.mkdir(parents=True, exist_ok=True)
            (w2pp / rel).write_bytes(b"fora da lista de permitidos\n")
        for rel in ("WYD.exe", "UI/itemicon01.wyt", "Lang/PT/não_ascii.txt", "Env/Field0101.map"):
            (glob / rel).parent.mkdir(parents=True, exist_ok=True)
            (glob / rel).write_bytes(b"fora da lista de permitidos\n")

        out = tmp / "out"
        do_import(w2pp, glob, out)
        a = (DATA / MANIFEST).read_text(encoding="utf-8").splitlines()
        b = (out / MANIFEST).read_text(encoding="utf-8").splitlines()
        check([x for x in a if not x.startswith("#")] == [x for x in b if not x.startswith("#")],
              "a importação de data/ reproduz o MANIFEST")
        imported = {rel for rel in read_manifest(out)}
        leaked = [rel for rel in outsiders if f"w2pp/{rel}" in imported]
        leaked += [rel for rel in ("WYD.exe", "UI/itemicon01.wyt", "Env/Field0101.map") if f"global/{rel}" in imported]
        check(not leaked, f"nada fora da lista de permitidos entrou ({', '.join(leaked) or 'nenhum'})")
        check(do_check(out) == 0, "o check aceita a saída da importação")
        victim = next(p for p in sorted((out / "w2pp").rglob("*")) if p.is_file())
        victim.write_bytes(victim.read_bytes() + b"\0")
        check(do_check(out) == 1, "o check acusa um arquivo alterado")
        try:
            do_import(w2pp, glob, w2pp / "out")
            check(False, "recusa saída dentro da origem")
        except SystemExit:
            check(True, "recusa saída dentro da origem")
    print("selftest:", "FALHOU" if failures else "ok")
    return 1 if failures else 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    i = sub.add_parser("import", help="copia os dados das instalações originais para data/")
    i.add_argument("--w2pp", required=True, help="raiz da distribuição W2PP (somente leitura)")
    i.add_argument("--global", dest="glob", required=True, help="instalação do WYD Global (somente leitura)")
    i.add_argument("--out", default=str(DATA), help="destino (padrão: data/ do repositório)")
    c = sub.add_parser("check", help="confere data/ com o MANIFEST")
    c.add_argument("--data", default=str(DATA))
    sub.add_parser("selftest", help="confere a importação e o check com os dados de data/")
    args = ap.parse_args()
    if args.cmd == "import":
        return do_import(args.w2pp, args.glob, args.out)
    if args.cmd == "check":
        return do_check(args.data)
    return selftest()


if __name__ == "__main__":
    sys.exit(main())
