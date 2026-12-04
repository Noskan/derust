#!/usr/bin/env python3
"""Roda os alvos de fuzzing do servidor (services/tmfuzz) contra o TMSrv e PacketFramer em Rust.

O alvo `client` carrega o TmWorld real de produção a partir da árvore montada de data/
(W2PP + WYD Global, via tools/server_boot_smoke.py). O alvo `sock` testa o PacketFramer com bytes
crus da rede sem ler arquivos.

Uso:
  python3 tools/fuzz_tmsrv.py [--tmfuzz BIN] [--tree DIR] [--target client|sock|all]
                              [--time SEGUNDOS] [--work DIR] [--jobs N] [--regress]

Sem --regress, cada alvo roda --time segundos a partir das sementes geradas mais o corpus de
regressão versionado (tests/fuzz/regress/<alvo>), e o corpus que ele cresce fica em
<work>/corpus/<alvo>. Qualquer panic ou violação de invariante grava a entrada em
<work>/crash/<alvo>/ e sai com código 1.
Com --regress, só reexecuta cada arquivo de tests/fuzz/regress/<alvo> (rápido, para o CI).
"""

import argparse
import concurrent.futures
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import server_boot_smoke  # noqa: E402  (build_tree: a árvore real, de data/)

TARGETS = ("client", "sock")
REGRESS = ROOT / "tests" / "fuzz" / "regress"


def default_tmfuzz_bin() -> Path:
    for profile in ("release-pgo", "release", "debug"):
        cand = ROOT / "services" / "target" / profile / "tmfuzz"
        if cand.is_file():
            return cand
    return ROOT / "services" / "target" / "release" / "tmfuzz"


def ensure_tree(tree_arg, work: Path) -> Path:
    if tree_arg:
        tree = Path(tree_arg).resolve()
        if not (tree / "TMSRV" / "Run").is_dir():
            raise SystemExit(f"falta {tree}/TMSRV/Run")
        return tree
    tree = work / "tree"
    if not (tree / "TMSRV" / "Run").is_dir():
        server_boot_smoke.build_tree(tree, None)
    return tree


def run_worker(cmd, env):
    return subprocess.run(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")


def fuzz(target: str, exe: Path, tree_arg, work: Path, seconds: int, jobs: int) -> bool:
    seeds = work / "seeds" / target
    corpus = work / "corpus" / target
    crash = work / "crash" / target
    seeds.mkdir(parents=True, exist_ok=True)
    corpus.mkdir(parents=True, exist_ok=True)
    crash.mkdir(parents=True, exist_ok=True)

    env = dict(os.environ, RUST_BACKTRACE="1")
    subprocess.run([str(exe), target, "--write-seeds", str(seeds)], env=env, check=True,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    base_cmd = [str(exe), target, "--time", str(seconds), "--max-len", "9000",
                "--corpus", str(corpus), "--seeds", str(seeds), "--artifact-dir", str(crash)]
    if target == "client":
        tree = ensure_tree(tree_arg, work)
        base_cmd += ["--tree", str(tree)]
    regress_dir = REGRESS / target
    if regress_dir.is_dir():
        base_cmd += ["--seeds", str(regress_dir)]

    print(f"== {target}: {seconds}s ({jobs} job(s)), corpus em {corpus}", flush=True)
    workers = max(1, jobs)
    cmds = [base_cmd + ["--seed", str(0x2026_1204 + j * 97_919)] for j in range(workers)]
    with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
        results = list(pool.map(lambda c: run_worker(c, env), cmds))

    combined = "\n".join(r.stdout for r in results)
    log = work / "log" / f"{target}.txt"
    log.parent.mkdir(parents=True, exist_ok=True)
    log.write_text(combined, encoding="utf-8")
    lines = [ln for ln in combined.splitlines() if not ln.startswith("[")]
    print("\n".join(lines[-40:]))
    found = sorted(crash.iterdir())
    failed_rc = [r.returncode for r in results if r.returncode != 0]
    if failed_rc or found:
        print(f"FALHA: {target} saiu com {failed_rc}; entradas em {crash}: {[p.name for p in found]}")
        return False
    return True


def regress(target: str, exe: Path, tree_arg, work: Path) -> bool:
    regress_dir = REGRESS / target
    files = sorted(p for p in regress_dir.iterdir() if p.is_file()) if regress_dir.is_dir() else []
    if not files:
        print(f"== {target}: sem entradas de regressão")
        return True
    cmd = [str(exe), target, "--regress"]
    if target == "client":
        cmd += ["--tree", str(ensure_tree(tree_arg, work))]
    cmd += [str(p) for p in files]
    env = dict(os.environ, RUST_BACKTRACE="1")
    r = run_worker(cmd, env)
    ok = r.returncode == 0
    print(f"== {target}: {len(files)} entrada(s) de regressão: {'OK' if ok else 'FALHA'}")
    if not ok:
        print("\n".join(ln for ln in r.stdout.splitlines() if not ln.startswith("["))[-6000:])
    return ok


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("legacy_build", nargs="?", help=argparse.SUPPRESS)
    ap.add_argument("--tmfuzz", help="binário tmfuzz em Rust (padrão: services/target/{release,debug}/tmfuzz)")
    ap.add_argument("--tree", help="árvore de jogo pré-montada (padrão: montada em <work>/tree)")
    ap.add_argument("--target", choices=[*TARGETS, "all"], default="all")
    ap.add_argument("--time", type=int, default=60, help="segundos por alvo (padrão 60)")
    ap.add_argument("--work", help="diretório de trabalho (padrão: temporário, apagado no fim)")
    ap.add_argument("--jobs", type=int, default=1, help="processos paralelos do fuzzer")
    ap.add_argument("--regress", action="store_true", help="só reexecuta tests/fuzz/regress")
    args = ap.parse_args()

    exe = Path(args.tmfuzz).resolve() if args.tmfuzz else default_tmfuzz_bin()
    if not exe.is_file():
        raise SystemExit(f"falta {exe} (compile com: cargo build --manifest-path services/Cargo.toml --release -p tmfuzz)")

    targets = list(TARGETS) if args.target == "all" else [args.target]
    tmp = None
    if args.work:
        work = Path(args.work).resolve()
        work.mkdir(parents=True, exist_ok=True)
    else:
        tmp = tempfile.mkdtemp(prefix="fuzz_tmsrv_")
        work = Path(tmp)
    ok = False
    try:
        ok = all([
            regress(t, exe, args.tree, work) if args.regress else fuzz(t, exe, args.tree, work, args.time, args.jobs)
            for t in targets
        ])
    finally:
        if tmp and ok:
            shutil.rmtree(tmp, ignore_errors=True)
    print("resultado:", "OK" if ok else f"FALHA (trabalho em {work})")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
