#!/usr/bin/env python3
"""Mede o que os cenários do TMSrv (services/tmscenario) alcançam do servidor Rust, com o llvm-cov.

Roda o binário tmscenario compilado com cobertura do rustc (RUSTFLAGS="-C instrument-coverage"),
junta o perfil gravado em LLVM_PROFILE_FILE e responde:

  handlers   cada exec_msg_* despachado por ProcessClientMessage (client_message.rs e
             dispatch_ext.rs): quantas vezes os cenários entraram nele e a fração das linhas
             dele que rodaram, por grupo;
  dbsrv      cada braço MSG_*_OPCODE do ProcessDBMessage (db_message.rs e db_message_player.rs);
  mensagens  cada mensagem `_NN_*` do Language.h usada no código Rust (NN_*): alcançada quando
             alguma linha de uso rodou;
  linhas     a cobertura de linhas por diretório de services/tmsrv-core/src e services/tmsrv/src.

Uso: python3 tools/coverage_map.py <tmscenario> [--tree <árvore>] [--work DIR] [--jobs N]
       [--summary ARQ] [--json ARQ] [--min-handlers N] [--llvm-version N] [--no-run]
     python3 tools/coverage_map.py selftest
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
TMSRV_CORE = ROOT / "services" / "tmsrv-core" / "src"
TMSRV_BIN = ROOT / "services" / "tmsrv" / "src"
CLIENT_DISPATCH = TMSRV_CORE / "systems" / "client_message.rs"
DELEGATED_DISPATCH = TMSRV_BIN / "world" / "dispatch_ext.rs"
DB_DISPATCH_FILES = [
    TMSRV_CORE / "systems" / "db_message.rs",
    TMSRV_CORE / "systems" / "db_message_player.rs",
]
LANGUAGE = ROOT / "shared" / "protocol" / "Language.h"
LINE_DIRS = [
    "services/tmsrv-core/src/systems",
    "services/tmsrv-core/src/dispatch",
    "services/tmsrv-core/src/items",
    "services/tmsrv-core/src/combat",
    "services/tmsrv-core/src/combine",
    "services/tmsrv-core/src/entities",
    "services/tmsrv-core/src/loaders",
    "services/tmsrv-core/src/world",
    "services/tmsrv/src/world",
    "services/tmsrv/src/sink",
]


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


def is_closure_symbol(name):
    """Detecta closures mangled do rustc (v0 `_RNC...` ou legacy `{{closure}}`)."""
    return name.startswith("_RNC") or "closure" in name


def line_count(cov, line):
    """Contagem da linha, ou da linha instrumentada anterior mais próxima (até 6 linhas)."""
    lines = cov["lines"]
    for ln in range(line, max(0, line - 6), -1):
        if ln in lines:
            return lines[ln]
    return None


def line_count_forward(cov, line, max_ahead=6):
    """Contagem da primeira linha instrumentada a partir de `line` (braços multi-linha de match)."""
    lines = cov["lines"]
    for ln in range(line, line + max_ahead + 1):
        if ln in lines:
            return lines[ln]
    return line_count(cov, line)


def function_span(cov, def_line):
    """(contagem de entradas, linhas da função) da função definida em def_line.

    No LCOV do rustc, a FN da função fica na própria linha do `pub fn` (ou até 3 linhas abaixo em
    assinaturas multi-linha), e closures internos geram FNs `_RNC...` dentro do mesmo corpo; o fim
    da função é a próxima FN que não é closure.
    """
    top_fns = [(ln, name, count) for ln, name, count in cov["fns"] if not is_closure_symbol(name)]
    for i, (ln, _name, count) in enumerate(top_fns):
        if def_line - 1 <= ln <= def_line + 3:
            end = top_fns[i + 1][0] if i + 1 < len(top_fns) else 1 << 30
            lines = {k: v for k, v in cov["lines"].items() if ln <= k < end}
            return count, lines
    return None, {}


# --- o código Rust do servidor ---------------------------------------------------------------

def strip_comments(src):
    """Tira comentários /* */ e // preservando os números de linha."""
    src = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), src, flags=re.S)
    return re.sub(r"//[^\n]*", "", src)


def strip_use_statements(src):
    """Remove blocos `use ...;` preservando quebras de linha (evita contar imports como usos)."""
    return re.sub(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?use\s+[^;]*;",
                  lambda m: "\n" * m.group(0).count("\n"), src)


def _extract_match_dispatch(path, fn_name):
    """Extrai [(handler, [opcodes], linha)] de um `match ... { ... }` dentro de `fn_name`."""
    text = strip_comments(path.read_text(encoding="utf-8", errors="replace"))
    lines = text.splitlines()
    # Mapa auxiliar de funções privadas no mesmo arquivo que chamam exatamente um exec_msg_*.
    helpers = {}
    cur_helper = None
    for line in lines:
        mh = re.match(r"\s*fn\s+(\w+)\s*\(", line)
        if mh:
            cur_helper = mh.group(1)
            helpers.setdefault(cur_helper, [])
        elif cur_helper:
            for call in re.findall(r"\b(exec_msg_\w+)\s*\(", line):
                if call not in helpers[cur_helper]:
                    helpers[cur_helper].append(call)

    out = []
    in_fn = False
    in_match = False
    depth = 0
    arm_msgs = []
    arm_line = 0
    arm_text = []

    def flush_arm():
        nonlocal arm_msgs, arm_line, arm_text
        if not arm_msgs:
            return
        body = "\n".join(arm_text)
        calls = re.findall(r"\b(exec_msg_\w+)\s*\(", body)
        if not calls:
            for hname, hcalls in helpers.items():
                if hcalls and re.search(rf"\b{re.escape(hname)}\s*\(", body):
                    calls = list(hcalls)
                    break
        if calls:
            out.append((calls[0], list(arm_msgs), arm_line))
        arm_msgs = []
        arm_line = 0
        arm_text = []

    for no, line in enumerate(lines, 1):
        if not in_fn:
            if re.search(rf"\bfn\s+{re.escape(fn_name)}\s*\(", line):
                in_fn = True
            continue
        if not in_match:
            if re.search(r"\bmatch\s+", line) and "{" in line:
                in_match = True
                depth = line.count("{") - line.count("}")
            continue

        if depth == 1:
            if "=>" in line:
                lhs, rhs = line.split("=>", 1)
                msgs = re.findall(r"\b(MSG_\w+_OPCODE)\b", lhs)
                if msgs:
                    flush_arm()
                    arm_msgs = msgs
                    arm_line = no
                    arm_text = [rhs]
                elif arm_msgs:
                    arm_text.append(line)
            else:
                lhs_msgs = re.findall(r"\b(MSG_\w+_OPCODE)\b", line)
                if lhs_msgs and not arm_msgs:
                    arm_msgs = lhs_msgs
                    arm_line = no
                elif arm_msgs:
                    arm_text.append(line)
        elif depth > 1 and arm_msgs:
            arm_text.append(line)

        depth += line.count("{") - line.count("}")
        if depth == 1 and arm_msgs and (line.rstrip().endswith(",") or line.rstrip().endswith("}")):
            flush_arm()
        if depth <= 0:
            flush_arm()
            break

    return out


def dispatch_table():
    """[(handler, [opcodes], linha)] na ordem de process_client_message + dispatch_delegated_opcode."""
    return (
        _extract_match_dispatch(CLIENT_DISPATCH, "process_client_message")
        + _extract_match_dispatch(DELEGATED_DISPATCH, "dispatch_delegated_opcode")
    )


def handler_group(path):
    """Agrupa o arquivo Rust do handler pelo domínio funcional (account, combat, combine, ...)."""
    stem = path.stem
    if stem in ("client_account", "client_login"):
        return "account"
    if stem in ("client_action", "client_combat_misc", "attack"):
        return "combat"
    if stem.startswith("combine_"):
        return "combine"
    if stem.startswith("item_") or stem.startswith("use_item_"):
        return "items"
    if stem.startswith("social_") or stem.startswith("whisper_"):
        return "social"
    if stem.startswith("trade_"):
        return "trade"
    if stem.startswith("quest_") or stem.startswith("world_"):
        return "world"
    return "outros"


def handler_definitions(root=TMSRV_CORE / "systems"):
    """{exec_msg_*: (arquivo, linha da definição)} em services/tmsrv-core/src/systems/*.rs."""
    defs = {}
    for path in sorted(root.rglob("*.rs")):
        text = strip_comments(path.read_text(encoding="utf-8", errors="replace"))
        for no, line in enumerate(text.splitlines(), 1):
            m = re.match(r"\s*pub(?:\([^)]*\))?\s+fn\s+(exec_msg_\w+)\s*\(", line)
            if m:
                defs.setdefault(m.group(1), (path, no))
    return defs


def db_cases(paths=DB_DISPATCH_FILES):
    """{MSG_*_OPCODE: [(arquivo, linha_do_corpo)]} dos braços do ProcessDBMessage."""
    cases = defaultdict(list)
    for path in paths:
        lines = strip_comments(path.read_text(encoding="utf-8", errors="replace")).splitlines()
        in_match = False
        depth = 0
        pending = []
        for no, line in enumerate(lines, 1):
            if not in_match:
                if re.search(r"\bmatch\s+opcode\b", line) and "{" in line:
                    in_match = True
                    depth = line.count("{") - line.count("}")
                continue
            if depth == 1:
                if "=>" in line:
                    lhs, rhs = line.split("=>", 1)
                    ops = pending + re.findall(r"\b(MSG_\w+_OPCODE)\b", lhs)
                    pending = []
                    if ops:
                        body_no = no
                        if rhs.strip() in ("", "{"):
                            body_no = no + 1
                        for op in ops:
                            cases[op].append((path, body_no))
                else:
                    ops = re.findall(r"\b(MSG_\w+_OPCODE)\b", line)
                    if ops and not re.search(r"\blet\b|\bif\b|\bsink\b", line):
                        pending.extend(ops)
            depth += line.count("{") - line.count("}")
            if depth <= 0:
                in_match = False
                pending = []
    return dict(cases)


def message_sites(roots=(TMSRV_CORE, TMSRV_BIN)):
    """({_NN_X}, {_NN_X: [(arquivo, linha)]}) dos usos de NN_* no código Rust."""
    known = set(re.findall(r"#define\s+(_NN_\w+)\s", LANGUAGE.read_text(encoding="utf-8", errors="replace")))
    norm_to_c = {name.lstrip("_").upper(): name for name in known}
    sites = defaultdict(list)
    for root in roots:
        for path in sorted(root.rglob("*.rs")):
            rel = path.relative_to(ROOT).as_posix()
            if "/metrics/" in rel or path.name.startswith("workload_"):
                continue
            text = strip_use_statements(strip_comments(path.read_text(encoding="utf-8", errors="replace")))
            for no, line in enumerate(text.splitlines(), 1):
                if re.match(r"\s*(?:pub(?:\([^)]*\))?\s+)?const\s+NN_", line):
                    continue
                for rust_name in re.findall(r"\b(NN_[A-Z0-9_]+)\b", line):
                    c_name = norm_to_c.get(rust_name)
                    if c_name:
                        sites[c_name].append((path, no))
    return known, sites


# --- o mapa ------------------------------------------------------------------------------------

def build_map(cov_files):
    def cov_of(path):
        return cov_files.get(os.path.normpath(str(path)))

    defs = handler_definitions()
    handlers = []
    for name, msgs, _ in dispatch_table():
        path, def_line = defs.get(name, (None, None))
        entry = {
            "handler": name,
            "messages": msgs,
            "file": str(path.relative_to(ROOT)) if path else None,
            "group": handler_group(path) if path else "outros",
            "calls": 0,
            "lines": 0,
            "lines_hit": 0,
        }
        cov = cov_of(path) if path else None
        if cov and def_line is not None:
            count, lines = function_span(cov, def_line)
            entry["calls"] = count or 0
            entry["lines"] = len(lines)
            entry["lines_hit"] = sum(1 for v in lines.values() if v > 0)
        handlers.append(entry)

    db = []
    for msg, locs in db_cases().items():
        total = 0
        for path, no in locs:
            cov = cov_of(path)
            if cov:
                total += line_count_forward(cov, no) or 0
        db.append({"message": msg, "lines": [no for _, no in locs], "count": total})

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


def short_handler_name(name):
    for prefix in ("exec_msg_", "Exec_MSG_"):
        if name.startswith(prefix):
            return name[len(prefix):]
    return name


def render_markdown(m):
    hs = m["handlers"]
    reached = [h for h in hs if h["calls"] > 0]
    used = [x for x in m["messages"] if x["sites"]]
    used_hit = [x for x in used if x["count"] > 0]
    db_hit = [x for x in m["dbsrv"] if x["count"] > 0]
    out = [
        "## Cobertura dos cenários do TMSrv (Rust, tmscenario)",
        "",
        f"- handlers do cliente alcançados: **{len(reached)} de {len(hs)}** ({pct(len(reached), len(hs))})",
        f"- respostas do DBSrv alcançadas: **{len(db_hit)} de {len(m['dbsrv'])}**",
        f"- mensagens `_NN_*` alcançadas: **{len(used_hit)} de {len(used)}** usadas no código "
        f"({len(m['messages']) - len(used)} do Language.h sem uso)",
        "",
        "| grupo | handlers | alcançados (entradas, linhas) | sem cenário |",
        "|---|---|---|---|",
    ]
    groups = defaultdict(list)
    for h in hs:
        groups[h["group"]].append(h)
    for g in sorted(groups):
        items = groups[g]
        hit = [
            f"{short_handler_name(h['handler'])} ({h['calls']}×, {pct(h['lines_hit'], h['lines'])})"
            for h in items
            if h["calls"] > 0
        ]
        miss = [short_handler_name(h["handler"]) for h in items if h["calls"] == 0]
        out.append(
            f"| {g} | {sum(1 for h in items if h['calls'] > 0)}/{len(items)} "
            f"| {', '.join(hit) or '—'} | {', '.join(miss) or '—'} |"
        )
    out += ["", "| diretório | linhas |", "|---|---|"]
    for d in m["line_dirs"]:
        out.append(f"| {d['dir']} | {d['lines_hit']} de {d['lines']} ({pct(d['lines_hit'], d['lines'])}) |")
    out += [
        "",
        "<details><summary>Respostas do DBSrv</summary>",
        "",
        "Alcançadas: " + (", ".join(f"`{x['message']}`" for x in db_hit) or "—"),
        "",
        "Sem cenário: " + (", ".join(f"`{x['message']}`" for x in m["dbsrv"] if not x["count"]) or "—"),
        "",
        "</details>",
        "",
        "<details><summary>Mensagens _NN_* alcançadas</summary>",
        "",
        ", ".join(f"`{x['message']}`" for x in used_hit) or "—",
        "",
        "</details>",
        "",
    ]
    return "\n".join(out)


# --- llvm --------------------------------------------------------------------------------------

def rust_llvm_tool(name):
    """Localiza `llvm-cov` / `llvm-profdata` do componente `llvm-tools-preview` da toolchain ativa."""
    rustc = shutil.which("rustc")
    if not rustc:
        return None
    try:
        sysroot = subprocess.run([rustc, "--print", "sysroot"], check=True, capture_output=True, text=True).stdout.strip()
        vv = subprocess.run([rustc, "-vV"], check=True, capture_output=True, text=True).stdout
        m = re.search(r"^host:\s*(\S+)", vv, re.M)
        if not m:
            return None
        cand = Path(sysroot) / "lib" / "rustlib" / m.group(1) / "bin" / name
        if cand.is_file():
            return str(cand)
    except OSError:
        return None
    except subprocess.CalledProcessError:
        return None
    return None


def llvm_tool(name, version):
    if version:
        exe = shutil.which(f"{name}-{version}")
        if not exe:
            sys.exit(f"{name}-{version} não encontrado no PATH")
        return exe
    bundled = rust_llvm_tool(name)
    if bundled:
        return bundled
    exe = shutil.which(name)
    if exe:
        return exe
    found = sorted(
        (int(p.name.rsplit("-", 1)[1]), str(p))
        for d in os.environ.get("PATH", "").split(os.pathsep)
        if os.path.isdir(d)
        for p in Path(d).glob(f"{name}-*")
        if p.name.rsplit("-", 1)[1].isdigit()
    )
    if not found:
        sys.exit(f"{name} não encontrado (instale rustup component add llvm-tools-preview ou passe --llvm-version)")
    return found[-1][1]


def resolve_tmscenario_exe(target_arg):
    p = Path(target_arg).resolve()
    if p.is_file():
        return p
    for cand in (p / "tmscenario", p / "release" / "tmscenario", p / "debug" / "tmscenario"):
        if cand.is_file():
            return cand
    sys.exit(f"binário tmscenario não encontrado em {p}")


def run(args):
    exe = resolve_tmscenario_exe(args.target)
    tree = Path(args.tree).resolve() if args.tree else (ROOT / "build" / "linux" / "game-tree")
    work = Path(args.work).resolve() if args.work else (exe.parent / "coverage")
    status = 0
    scenario_count = 0
    if not args.no_run:
        if work.exists():
            for f in work.glob("*.prof*"):
                f.unlink()
        work.mkdir(parents=True, exist_ok=True)
        env = dict(os.environ, LLVM_PROFILE_FILE=str(work / "scenario-%p-%m.profraw"))
        print(f"rodando os cenários com perfil em {work}", flush=True)
        proc = subprocess.run([str(exe), str(tree), "-j", str(args.jobs)], env=env, capture_output=True, text=True)
        if proc.stdout:
            sys.stdout.write(proc.stdout)
        if proc.stderr:
            sys.stderr.write(proc.stderr)
        status = proc.returncode
        ms = re.search(r"(\d+)\s+de\s+(\d+)\s+cenário\(s\)", proc.stdout or "")
        if ms:
            scenario_count = int(ms.group(2))
    profiles = sorted(work.glob("scenario-*.profraw"))
    if not profiles:
        sys.exit(f"nenhum scenario-*.profraw em {work} (o tmscenario foi compilado com -C instrument-coverage?)")
    profdata = work / "scenarios.profdata"
    subprocess.run(
        [llvm_tool("llvm-profdata", args.llvm_version), "merge", "-sparse", "-o", str(profdata), *map(str, profiles)],
        check=True,
    )
    lcov = subprocess.run(
        [
            llvm_tool("llvm-cov", args.llvm_version),
            "export",
            "-format=lcov",
            f"-instr-profile={profdata}",
            "--ignore-filename-regex=\\.cargo|/rustc/|services/tmscenario/",
            str(exe),
        ],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    m = build_map(parse_lcov(lcov))
    m["scenarios"] = scenario_count or len(profiles)
    md = render_markdown(m)
    if args.summary:
        with open(args.summary, "a", encoding="utf-8") as f:
            f.write(md + "\n")
    else:
        print(md)
    if args.json:
        Path(args.json).write_text(json.dumps(m, indent=1, ensure_ascii=False), encoding="utf-8")
    reached = sum(1 for h in m["handlers"] if h["calls"] > 0)
    print(f"{m['scenarios']} cenário(s); {reached} de {len(m['handlers'])} handlers alcançados", file=sys.stderr)
    if status:
        print(f"o tmscenario saiu com {status}", file=sys.stderr)
        return 1
    if args.min_handlers and reached < args.min_handlers:
        print(f"menos handlers alcançados que o mínimo ({reached} < {args.min_handlers})", file=sys.stderr)
        return 1
    return 0


# --- selftest ----------------------------------------------------------------------------------

def selftest():
    table = dispatch_table()
    defs = handler_definitions()
    called = set()
    for p in (CLIENT_DISPATCH, DELEGATED_DISPATCH):
        called.update(re.findall(r"\b(exec_msg_\w+)\s*\(", strip_comments(p.read_text(encoding="utf-8", errors="replace"))))
    assert {h for h, _, _ in table} == called, sorted(called - {h for h, _, _ in table})
    missing = [h for h, _, _ in table if h not in defs]
    assert not missing, f"handlers sem definição: {missing}"
    assert all(msgs for _, msgs, _ in table)
    assert len(table) >= 60, f"esperado >= 60 handlers, achei {len(table)}"
    dbs = db_cases()
    assert len(dbs) > 20, len(dbs)
    known, sites = message_sites()
    assert len(known) > 300 and len(sites) > 80, (len(known), len(sites))

    with tempfile.TemporaryDirectory() as tmp:
        src = Path(tmp) / "a.rs"
        lcov = (
            f"SF:{src}\n"
            "FN:2,_RNvNt1f\n"
            "FN:4,_RNCNvNt1f0B7_\n"
            "FN:9,_RNvNt1g\n"
            "FNDA:3,_RNvNt1f\n"
            "FNDA:3,_RNCNvNt1f0B7_\n"
            "FNDA:0,_RNvNt1g\n"
            "DA:2,3\nDA:3,3\nDA:4,3\nDA:5,0\nDA:9,0\nDA:10,0\nend_of_record\n"
        )
        files = parse_lcov(lcov)
        cov = files[os.path.normpath(str(src))]
        count, lines = function_span(cov, 2)
        assert count == 3 and lines == {2: 3, 3: 3, 4: 3, 5: 0}, (count, lines)
        assert function_span(cov, 9)[0] == 0
        assert function_span(cov, 20)[0] is None
        assert line_count(cov, 6) == 0 and line_count(cov, 3) == 3 and line_count(cov, 1) is None

    md = render_markdown(
        {
            "handlers": [
                {
                    "handler": "exec_msg_teste",
                    "messages": ["MSG_TESTE_OPCODE"],
                    "file": "x",
                    "group": "g",
                    "calls": 2,
                    "lines": 4,
                    "lines_hit": 3,
                }
            ],
            "dbsrv": [{"message": "MSG_DBX_OPCODE", "lines": [1], "count": 0}],
            "messages": [{"message": "_NN_X", "sites": 1, "count": 1}],
            "line_dirs": [{"dir": "d", "lines": 0, "lines_hit": 0}],
        }
    )
    assert "**1 de 1**" in md and "teste (2×, 75%)" in md, md
    print(
        f"coverage_map selftest ok: {len(table)} handlers, {len(dbs)} respostas do DBSrv, "
        f"{len(sites)} de {len(known)} mensagens usadas no código"
    )
    return 0


def main():
    if len(sys.argv) == 2 and sys.argv[1] == "selftest":
        return selftest()
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("target", help="binário tmscenario (ou diretório contendo tmscenario) compilado com cobertura")
    ap.add_argument("--tree", help="árvore do servidor (padrão: build/linux/game-tree)")
    ap.add_argument("--work", help="diretório dos perfis (padrão: <target>/coverage)")
    ap.add_argument("-j", "--jobs", type=int, default=4, help="cenários em paralelo (padrão: 4)")
    ap.add_argument("--summary", help="acrescenta o relatório em Markdown a este arquivo")
    ap.add_argument("--json", help="grava o mapa em JSON")
    ap.add_argument("--min-handlers", type=int, default=0, help="mínimo de handlers alcançados")
    ap.add_argument("--llvm-version", help="sufixo das ferramentas do LLVM (llvm-cov-N)")
    ap.add_argument("--no-run", action="store_true", help="usa os perfis que já estão em --work")
    return run(ap.parse_args())


if __name__ == "__main__":
    sys.exit(main())
