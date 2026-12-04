#!/usr/bin/env python3
"""Mede o que os cenários do TMSrv (tests/scenario) alcançam do servidor, com o llvm-cov.

Roda o scenario_tests de um build com cobertura do clang (-fprofile-instr-generate
-fcoverage-mapping), junta o perfil de cada cenário (o executor grava um scenario-<nome>.profraw
por cenário, sem a carga do mundo) e responde:

  handlers   cada Exec_MSG_* do ProcessClientMessage: quantas vezes um cenário entrou nele e a
             fração das linhas dele que rodaram, por grupo (server/tmsrv/handlers/<grupo>);
  dbsrv      cada `case _MSG_*` do ProcessDBMessage (as respostas do DBSrv) que rodou;
  mensagens  cada mensagem `_NN_*` do Language.h usada no código: alcançada quando alguma linha
             que a usa rodou (a linha rodar não garante que a mensagem saiu: é o limite da medida);
  linhas     a cobertura de linhas por diretório de server/tmsrv e server/common.

Entrar num handler não é testá-lo: a saída de T2 (docs/TESTES.md) pede um cenário que confira a
resposta. O mapa mostra onde ainda não há cenário nenhum.

Uso: python3 tools/coverage_map.py <build> [--tree <árvore>] [--work DIR] [--summary ARQ]
       [--json ARQ] [--min-handlers N] [--llvm-version N] [--no-run]
     python3 tools/coverage_map.py selftest

  <build>         o diretório do build com cobertura (tem tests/scenario/scenario_tests)
  --tree          a árvore do servidor (padrão: <build>/game-tree)
  --work          onde ficam os perfis (padrão: <build>/coverage)
  --summary       acrescenta o relatório em Markdown a ARQ (no CI, $GITHUB_STEP_SUMMARY);
                  sem ele, o relatório sai na saída padrão
  --json          grava o mapa em JSON
  --min-handlers  falha (saída 1) com menos de N handlers alcançados: a catraca do CI
  --llvm-version  usa llvm-profdata-N e llvm-cov-N (a versão do clang do build)
  --no-run        não roda os cenários; usa os perfis que já estão em --work
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TMSRV = ROOT / "server" / "tmsrv"
DISPATCH = TMSRV / "net" / "ProcessClientMessage.cpp"
DB_DISPATCH = TMSRV / "net" / "ProcessDBMessage.cpp"
LANGUAGE = ROOT / "shared" / "protocol" / "Language.h"
LINE_DIRS = ["server/tmsrv/core", "server/tmsrv/entities", "server/tmsrv/handlers", "server/tmsrv/net",
             "server/tmsrv/systems", "server/common"]


# --- lcov ------------------------------------------------------------------------------------

def parse_lcov(text):
    """{arquivo absoluto: {"lines": {linha: contagem}, "fns": [(linha, nome, contagem)]}}."""
    files = {}
    cur = None
    fn_line = {}
    for raw in text.splitlines():
        if raw.startswith("SF:"):
            cur = {"lines": {}, "fns": []}
            files[os.path.normpath(raw[3:])] = cur
            fn_line = {}
        elif cur is None:
            continue
        elif raw.startswith("FN:"):
            line, name = raw[3:].split(",", 1)
            fn_line[name] = int(line)
        elif raw.startswith("FNDA:"):
            count, name = raw[5:].split(",", 1)
            if name in fn_line:
                cur["fns"].append((fn_line[name], name, int(count)))
        elif raw.startswith("DA:"):
            parts = raw[3:].split(",")
            cur["lines"][int(parts[0])] = int(parts[1])
        elif raw == "end_of_record":
            cur["fns"].sort()
            cur = None
    return files


def line_count(cov, line):
    """A contagem da linha, ou da linha instrumentada anterior mais próxima (comandos que
    continuam em outra linha); None quando o arquivo não tem linha instrumentada antes."""
    lines = cov["lines"]
    for ln in range(line, max(0, line - 6), -1):
        if ln in lines:
            return lines[ln]
    return None


def function_span(cov, def_line):
    """(contagem de entradas, linhas da função) da função definida em def_line: a FN do lcov fica
    na linha da chave, logo depois da assinatura; a função vai até a próxima FN do arquivo."""
    fns = cov["fns"]
    for i, (ln, _name, count) in enumerate(fns):
        if def_line <= ln <= def_line + 3:
            end = fns[i + 1][0] if i + 1 < len(fns) else 1 << 30
            lines = {k: v for k, v in cov["lines"].items() if ln <= k < end}
            return count, lines
    return None, {}


# --- o código do servidor ----------------------------------------------------------------------

def strip_comments(src):
    """Tira os comentários /* */ e // preservando as quebras de linha (os números de linha)."""
    src = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), src, flags=re.S)
    return re.sub(r"//[^\n]*", "", src)


def dispatch_table(path=DISPATCH):
    """[(handler, [tipos de mensagem], linha do primeiro case)] na ordem do switch do
    ProcessClientMessage: os `case _MSG_X:` seguidos da chamada Exec_MSG_Y(...)."""
    out = []
    pending = []
    in_switch = False
    for no, line in enumerate(strip_comments(path.read_text(encoding="utf-8", errors="replace")).splitlines(), 1):
        if re.match(r"\s*void\s+ProcessClientMessage\s*\(", line):
            in_switch = True
        if not in_switch:
            continue
        for msg in re.findall(r"case\s+(_MSG_\w+)\s*:", line):
            pending.append((msg, no))
        call = re.search(r"\b(Exec_MSG_\w+)\s*\(", line)
        if call and pending:
            out.append((call.group(1), [m for m, _ in pending], pending[0][1]))
            pending = []
        elif re.search(r"\bbreak\s*;|\breturn\b", line) and not call:
            pending = []
    return out


def handler_definitions(root=TMSRV):
    """{Exec_MSG_X: (arquivo, linha da definição)} nos .cpp de server/tmsrv."""
    defs = {}
    for path in sorted(root.rglob("*.cpp")):
        text = strip_comments(path.read_text(encoding="utf-8", errors="replace"))
        for no, line in enumerate(text.splitlines(), 1):
            m = re.match(r"\s*void\s+(Exec_MSG_\w+)\s*\(", line)
            if m and not line.rstrip().endswith(";"):
                defs.setdefault(m.group(1), (path, no))
    return defs


def db_cases(path=DB_DISPATCH):
    """{tipo: [linhas]} dos `case _MSG_*:` do ProcessDBMessage (um tipo pode ter mais de um case)."""
    text = strip_comments(path.read_text(encoding="utf-8", errors="replace"))
    cases = defaultdict(list)
    for no, line in enumerate(text.splitlines(), 1):
        for m in re.findall(r"case\s+(_MSG_\w+)\s*:", line):
            cases[m].append(no)
    return dict(cases)


def message_sites(roots=(TMSRV, ROOT / "server" / "common")):
    """{_NN_X: [(arquivo, linha)]} dos usos das mensagens no código (fora o Language.h)."""
    known = set(re.findall(r"#define\s+(_NN_\w+)\s", LANGUAGE.read_text(encoding="utf-8", errors="replace")))
    sites = defaultdict(list)
    for root in roots:
        for path in sorted(root.rglob("*.cpp")):
            # core/Rejects.cpp lista as mensagens (nomes e as que não são recusa) como dado, sem usar.
            if path.name == "Rejects.cpp":
                continue
            text = strip_comments(path.read_text(encoding="utf-8", errors="replace"))
            for no, line in enumerate(text.splitlines(), 1):
                for name in re.findall(r"\b(_NN_\w+)\b", line):
                    if name in known:
                        sites[name].append((path, no))
    return known, sites


# --- o mapa ------------------------------------------------------------------------------------

def build_map(cov_files):
    def cov_of(path):
        return cov_files.get(os.path.normpath(str(path)))

    defs = handler_definitions()
    handlers = []
    for name, msgs, _ in dispatch_table():
        path, def_line = defs.get(name, (None, None))
        entry = {"handler": name, "messages": msgs, "file": str(path.relative_to(ROOT)) if path else None,
                 "group": path.parent.name if path and path.parent.parent.name == "handlers" else "outros",
                 "calls": 0, "lines": 0, "lines_hit": 0}
        cov = cov_of(path) if path else None
        if cov:
            count, lines = function_span(cov, def_line)
            entry["calls"] = count or 0
            entry["lines"] = len(lines)
            entry["lines_hit"] = sum(1 for v in lines.values() if v > 0)
        handlers.append(entry)

    db = []
    cov = cov_of(DB_DISPATCH)
    for msg, lines in db_cases().items():
        db.append({"message": msg, "lines": lines, "count": sum((line_count(cov, no) or 0) for no in lines) if cov else 0})

    known, sites = message_sites()
    messages = []
    for name in sorted(known):
        hit = 0
        for path, no in sites.get(name, []):
            c = cov_of(path)
            hit += (line_count(c, no) or 0) if c else 0
        messages.append({"message": name, "sites": len(sites.get(name, [])), "count": hit})

    dirs = []
    for d in LINE_DIRS:
        prefix = os.path.normpath(str(ROOT / d)) + os.sep
        total = hit = 0
        for path, c in cov_files.items():
            if path.startswith(prefix):
                total += len(c["lines"])
                hit += sum(1 for v in c["lines"].values() if v > 0)
        dirs.append({"dir": d, "lines": total, "lines_hit": hit})
    return {"handlers": handlers, "dbsrv": db, "messages": messages, "line_dirs": dirs}


def pct(a, b):
    return f"{100.0 * a / b:.0f}%" if b else "—"


def render_markdown(m):
    hs = m["handlers"]
    reached = [h for h in hs if h["calls"] > 0]
    used = [x for x in m["messages"] if x["sites"]]
    used_hit = [x for x in used if x["count"] > 0]
    db_hit = [x for x in m["dbsrv"] if x["count"] > 0]
    out = ["## Cobertura dos cenários do TMSrv (tests/scenario)", "",
           f"- handlers do cliente alcançados: **{len(reached)} de {len(hs)}** ({pct(len(reached), len(hs))})",
           f"- respostas do DBSrv alcançadas: **{len(db_hit)} de {len(m['dbsrv'])}**",
           f"- mensagens `_NN_*` alcançadas: **{len(used_hit)} de {len(used)}** usadas no código "
           f"({len(m['messages']) - len(used)} do Language.h sem uso)", "",
           "| grupo | handlers | alcançados (entradas, linhas) | sem cenário |", "|---|---|---|---|"]
    groups = defaultdict(list)
    for h in hs:
        groups[h["group"]].append(h)
    for g in sorted(groups):
        items = groups[g]
        hit = [f"{h['handler'][9:]} ({h['calls']}×, {pct(h['lines_hit'], h['lines'])})" for h in items if h["calls"] > 0]
        miss = [h["handler"][9:] for h in items if h["calls"] == 0]
        out.append(f"| {g} | {sum(1 for h in items if h['calls'] > 0)}/{len(items)} | {', '.join(hit) or '—'} | {', '.join(miss) or '—'} |")
    out += ["", "| diretório | linhas |", "|---|---|"]
    for d in m["line_dirs"]:
        out.append(f"| {d['dir']} | {d['lines_hit']} de {d['lines']} ({pct(d['lines_hit'], d['lines'])}) |")
    out += ["", "<details><summary>Respostas do DBSrv</summary>", "",
            "Alcançadas: " + (", ".join(f"`{x['message']}`" for x in db_hit) or "—"), "",
            "Sem cenário: " + (", ".join(f"`{x['message']}`" for x in m["dbsrv"] if not x["count"]) or "—"),
            "", "</details>", "",
            "<details><summary>Mensagens _NN_* alcançadas</summary>", "",
            ", ".join(f"`{x['message']}`" for x in used_hit) or "—", "", "</details>", ""]
    return "\n".join(out)


# --- llvm --------------------------------------------------------------------------------------

def llvm_tool(name, version):
    if version:
        exe = shutil.which(f"{name}-{version}")
        if not exe:
            sys.exit(f"{name}-{version} não encontrado no PATH")
        return exe
    exe = shutil.which(name)
    if exe:
        return exe
    found = sorted((int(p.name.rsplit("-", 1)[1]), str(p)) for d in os.environ.get("PATH", "").split(os.pathsep)
                   if os.path.isdir(d) for p in Path(d).glob(f"{name}-*") if p.name.rsplit("-", 1)[1].isdigit())
    if not found:
        sys.exit(f"{name} não encontrado no PATH (use --llvm-version)")
    return found[-1][1]


def run(args):
    build = Path(args.build).resolve()
    exe = build / "tests" / "scenario" / "scenario_tests"
    if not exe.exists():
        sys.exit(f"{exe} não existe (o build com cobertura tem o alvo scenario_tests?)")
    tree = Path(args.tree).resolve() if args.tree else build / "game-tree"
    work = Path(args.work).resolve() if args.work else build / "coverage"
    status = 0
    if not args.no_run:
        if work.exists():
            for f in work.glob("*.prof*"):
                f.unlink()
        work.mkdir(parents=True, exist_ok=True)
        env = dict(os.environ, LLVM_PROFILE_FILE=str(work / "runner-%p.profraw"))
        print(f"rodando os cenários com perfil em {work}", flush=True)
        status = subprocess.run([str(exe), str(tree)], env=env).returncode
    profiles = sorted(work.glob("scenario-*.profraw"))
    if not profiles:
        sys.exit(f"nenhum scenario-*.profraw em {work} (o build tem -fprofile-instr-generate?)")
    profdata = work / "scenarios.profdata"
    subprocess.run([llvm_tool("llvm-profdata", args.llvm_version), "merge", "-sparse", "-o", str(profdata),
                    *map(str, profiles)], check=True)
    lcov = subprocess.run([llvm_tool("llvm-cov", args.llvm_version), "export", "-format=lcov",
                           f"-instr-profile={profdata}", str(exe)], check=True, capture_output=True, text=True).stdout
    m = build_map(parse_lcov(lcov))
    m["scenarios"] = len(profiles)
    md = render_markdown(m)
    if args.summary:
        with open(args.summary, "a", encoding="utf-8") as f:
            f.write(md + "\n")
    else:
        print(md)
    if args.json:
        Path(args.json).write_text(json.dumps(m, indent=1, ensure_ascii=False), encoding="utf-8")
    reached = sum(1 for h in m["handlers"] if h["calls"] > 0)
    print(f"{len(profiles)} cenário(s); {reached} de {len(m['handlers'])} handlers alcançados", file=sys.stderr)
    if status:
        print(f"o scenario_tests saiu com {status}", file=sys.stderr)
        return 1
    if args.min_handlers and reached < args.min_handlers:
        print(f"menos handlers alcançados que o mínimo ({reached} < {args.min_handlers})", file=sys.stderr)
        return 1
    return 0


# --- selftest ----------------------------------------------------------------------------------

def selftest():
    # O despacho e as definições do código de hoje: cada handler chamado existe, e a extração não
    # perde handlers (um handler novo entra no mapa sem mexer aqui).
    table = dispatch_table()
    defs = handler_definitions()
    called = set(re.findall(r"\b(Exec_MSG_\w+)\s*\(", strip_comments(DISPATCH.read_text(encoding="utf-8", errors="replace"))))
    assert {h for h, _, _ in table} == called, sorted(called - {h for h, _, _ in table})
    missing = [h for h, _, _ in table if h not in defs]
    assert not missing, f"handlers sem definição: {missing}"
    assert all(msgs for _, msgs, _ in table)
    assert len(db_cases()) > 10
    known, sites = message_sites()
    assert len(known) > 300 and len(sites) > 100, (len(known), len(sites))

    # O lcov: as FN na linha da chave, a função até a próxima FN, linhas de continuação.
    with tempfile.TemporaryDirectory() as tmp:
        src = Path(tmp) / "a.cpp"
        lcov = (f"SF:{src}\nFN:2,_Z1fv\nFN:9,_Z1gv\nFNDA:3,_Z1fv\nFNDA:0,_Z1gv\n"
                "DA:2,3\nDA:3,3\nDA:4,0\nDA:9,0\nDA:10,0\nend_of_record\n")
        files = parse_lcov(lcov)
        cov = files[os.path.normpath(str(src))]
        count, lines = function_span(cov, 1)
        assert count == 3 and lines == {2: 3, 3: 3, 4: 0}, (count, lines)
        assert function_span(cov, 8)[0] == 0
        assert function_span(cov, 20)[0] is None
        assert line_count(cov, 5) == 0 and line_count(cov, 3) == 3 and line_count(cov, 1) is None

    md = render_markdown({"handlers": [{"handler": "Exec_MSG_Teste", "messages": ["_MSG_Teste"], "file": "x", "group": "g",
                                        "calls": 2, "lines": 4, "lines_hit": 3}],
                          "dbsrv": [{"message": "_MSG_DBX", "lines": [1], "count": 0}],
                          "messages": [{"message": "_NN_X", "sites": 1, "count": 1}],
                          "line_dirs": [{"dir": "d", "lines": 0, "lines_hit": 0}]})
    assert "**1 de 1**" in md and "Teste (2×, 75%)" in md, md
    print(f"coverage_map selftest ok: {len(table)} handlers, {len(db_cases())} respostas do DBSrv, "
          f"{len(sites)} de {len(known)} mensagens usadas no código")
    return 0


def main():
    if len(sys.argv) == 2 and sys.argv[1] == "selftest":
        return selftest()
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("build", help="build com cobertura do clang (tem tests/scenario/scenario_tests)")
    ap.add_argument("--tree", help="árvore do servidor (padrão: <build>/game-tree)")
    ap.add_argument("--work", help="diretório dos perfis (padrão: <build>/coverage)")
    ap.add_argument("--summary", help="acrescenta o relatório em Markdown a este arquivo")
    ap.add_argument("--json", help="grava o mapa em JSON")
    ap.add_argument("--min-handlers", type=int, default=0, help="mínimo de handlers alcançados")
    ap.add_argument("--llvm-version", help="sufixo das ferramentas do LLVM (llvm-cov-N)")
    ap.add_argument("--no-run", action="store_true", help="usa os perfis que já estão em --work")
    return run(ap.parse_args())


if __name__ == "__main__":
    sys.exit(main())
