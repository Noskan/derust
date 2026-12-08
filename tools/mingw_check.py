#!/usr/bin/env python3
"""Checagem cruzada do cliente com mingw-w64 i686 (Linux): rede de segurança complementar ao build MSVC.

Os servidores são escritos em Rust em services/ e não entram aqui.

O que faz:
  1. Gera shims de headers do sistema cujo nome difere só em maiúsculas/minúsculas
     (ex.: <Windows.h> -> <windows.h>), já que o mingw no Linux é case-sensitive.
  2. Compila todas as TUs de client/src.
  3. Linka e executa no wine (se disponível) os testes do cliente em tests/, com os fontes de
     client/src/common. O tmproject_characterization_tests roda nos dados reais: a camada do
     cliente e a árvore do servidor que os geradores montam de data/ (como no CTest). Linka também
     o LoginClient.exe (tools/login_client), que o tools/server_boot_smoke.py usa contra os
     servidores Linux.
  4. Compara os avisos do GCC de uma lista curada (WARN_TRACKED: sombreamento, não inicializada,
     fora dos limites, memset/memcpy suspeitos, return ausente...) com a linha de base em
     tools/mingw_warning_baseline.txt. A checagem falha se um arquivo ganhar avisos de algum tipo;
     se perder, pede para atualizar a linha de base (--update-warning-baseline).

As TUs que hoje só compilam no MSVC ficam em tools/mingw_known_failures.txt. A checagem
falha se uma TU fora dessa lista não compilar e avisa quando uma TU da lista passar a
compilar (para que seja removida da lista).

Uso: python3 tools/mingw_check.py [--jobs N] [--no-wine] [--keep DIR] [--update-warning-baseline]
"""

import argparse
import concurrent.futures as cf
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CXX = "i686-w64-mingw32-g++"
AR = "i686-w64-mingw32-ar"
WINDRES = "i686-w64-mingw32-windres"
KNOWN = ROOT / "tools" / "mingw_known_failures.txt"


def gcc_major():
    out = subprocess.run([CXX, "-dumpversion"], capture_output=True, text=True).stdout.strip()
    m = re.match(r"\d+", out)
    return m.group(0) if m else "unknown"


# Um arquivo por versão principal do GCC: versões diferentes emitem conjuntos de avisos diferentes.
WARN_BASELINE = ROOT / "tools" / f"mingw_warning_baseline-gcc{gcc_major() if shutil.which(CXX) else 'unknown'}.txt"

# Avisos acompanhados (os demais ficam desligados). -O2 é necessário para os que dependem de
# análise de fluxo (maybe-uninitialized, array-bounds, stringop-overflow, null-dereference...).
WARN_TRACKED = [
    "shadow", "uninitialized", "maybe-uninitialized", "array-bounds", "stringop-overflow",
    "stringop-overread", "restrict", "sizeof-pointer-memaccess", "sizeof-array-argument",
    "sizeof-array-div", "sizeof-pointer-div", "memset-elt-size", "memset-transposed-args",
    "return-type", "return-local-addr", "delete-incomplete", "free-nonheap-object",
    "use-after-free", "dangling-pointer", "overflow", "div-by-zero", "init-self",
    "endif-labels", "nonnull", "nonnull-compare", "null-dereference", "sequence-point",
    "misleading-indentation", "duplicated-cond", "duplicated-branches", "tautological-compare",
    "bool-compare", "bool-operation", "shift-negative-value", "shift-count-overflow",
    "shift-count-negative", "strict-aliasing", "logical-op",
]
WARN_FLAGS = ["-O2", "-Wno-all", "-Wno-extra", "-Wno-write-strings", "-Wno-narrowing",
              "-Wno-conversion-null", "-Wno-int-to-pointer-cast", "-Wno-pointer-arith", "-Wno-multichar"]
WARN_FLAGS += [f"-W{w}" for w in WARN_TRACKED]
WARN_RX = re.compile(r"^(?P<path>[^:]+):(?P<line>\d+):(?P<col>\d+): warning: (?P<msg>.*) \[-W(?P<flag>[a-z0-9-]+)(?:=\d*)?\]$")

COMMON_FLAGS = [
    "-std=gnu++17", "-fpermissive", *WARN_FLAGS, "-fms-extensions",
    "-DWIN32", "-D_WINDOWS",
    # mingw-w64 mais antigos (ex.: Ubuntu 24.04) incluem <strsafe.h> a partir de <dshow.h>,
    # que redefine sprintf/strcpy/strcat como macros de deprecação.
    "-DSTRSAFE_NO_DEPRECATE",
    # Ponto flutuante em SSE2, como o MSVC Win32 (/arch:SSE2 é o padrão). O x87 do GCC i686 usa
    # precisão intermediária de 80 bits e muda resultados de BASE_GetCurrentScore conforme a otimização.
    # -mstackrealign garante alinhamento de 16 bytes do %esp na entrada de callbacks Win32/DirectX antes de SSE2/FFI Rust.
    "-msse2", "-mfpmath=sse", "-mstackrealign",
    # O MSVC Win32 não aplica TBAA (strict aliasing); o código legado do cliente converte ponteiros
    # entre tipos de layout compatível (TMVector3/D3DXVECTOR3, MSG_STANDARD/pacotes, HUMAN_LOOKINFO/LOOK_INFO).
    "-fno-strict-aliasing",
    # time_t de 64 bits, como no MSVC Win32 (mantém as travas de ABI de ProtocolLayoutCheck.cpp).
    "-D__MINGW_USE_VC2005_COMPAT",
]

# Módulo -> (diretórios de include, flags extras, objetos entram no link?)
MODULES = {
    "client/src": (["shared", "client/src", "client/third_party/imgui", "client/third_party/imgui/backends"], ["-D_MBCS"], True),
    "client/third_party/imgui": (["client/third_party/imgui", "client/third_party/imgui/backends"], ["-w"], True),
    "tests/tmproject_characterization_tests.cpp": (["shared", "client/src"], ["-D_MBCS"], True),
    "tools/login_client": (["shared", "client/src"], ["-D_MBCS"], True),
}

# Testes do cliente: linkados com estes fontes do cliente (como em tests/CMakeLists.txt), não com w2pp_common.
CLIENT_TEST_SOURCES = [f"client/src/common/{n}.cpp" for n in ("Basedef", "BaseItem", "BaseCombat", "BaseWorld")] + \
    ["client/src/core/TMGlobal.cpp", "client/src/core/TMLog.cpp"]
# Cliente de teste do login: linkado como LoginClient.exe, mas não executado
# aqui (precisa dos servidores no ar; quem o roda é tools/server_boot_smoke.py).
LOGIN_CLIENT_SOURCES = CLIENT_TEST_SOURCES + ["client/src/net/CPSock.cpp"]

SYS_INCLUDE = re.compile(rb'^[ \t]*#[ \t]*include[ \t]*<([^>]+)>', re.M)


def sysroot_include():
    out = subprocess.run([CXX, "-print-sysroot"], capture_output=True, text=True).stdout.strip()
    cands = [Path(out) / "include"] if out else []
    cands += [Path("/usr/i686-w64-mingw32/include"), Path("/usr/i686-w64-mingw32/sys-root/mingw/include")]
    for c in cands:
        if (c / "windows.h").exists():
            return c
    sys.exit("mingw-w64 i686 nao encontrado (instale mingw-w64 / g++-mingw-w64-i686)")


def make_shims(sources, shim_dir, inc_root):
    lower = {p.name.lower(): p.name for p in inc_root.iterdir() if p.is_file()}
    wanted = set()
    for s in sources:
        for m in SYS_INCLUDE.finditer(s.read_bytes()):
            wanted.add(m.group(1).decode("latin1"))
    made = []
    for h in sorted(wanted):
        if "/" in h or (inc_root / h).exists():
            continue
        real = lower.get(h.lower())
        if real and real != h:
            (shim_dir / h).write_text(f"#include <{real}>\n")
            made.append(f"{h} -> {real}")
    return made


def module_of(rel):
    for mod in MODULES:
        if rel == mod or rel.startswith(mod + "/"):
            return mod
    return None


def compile_tu(src, work, shim_dir):
    rel = src.relative_to(ROOT).as_posix()
    incs, extra, want_obj = MODULES[module_of(rel)]
    obj = work / "obj" / (rel.replace("/", "_") + ".o")
    cmd = [CXX, *COMMON_FLAGS, *extra, f"-I{shim_dir}"] + [f"-I{ROOT / i}" for i in incs]
    # Todas as TUs geram objeto (necessário para os avisos de fluxo); só alguns módulos são linkados.
    cmd += ["-c", str(src), "-o", str(obj)]
    r = subprocess.run(cmd, capture_output=True, text=True, errors="replace")
    errs = [l for l in r.stderr.splitlines() if " error: " in l or "fatal error" in l]
    warns = set()
    for l in r.stderr.splitlines():
        m = WARN_RX.match(l)
        if m and m.group("flag") in WARN_TRACKED:
            path = Path(m.group("path")).resolve()
            if ROOT in path.parents:
                warns.add((path.relative_to(ROOT).as_posix(), int(m.group("line")), m.group("flag"), m.group("msg")))
    return rel, r.returncode == 0, errs[:5], obj if want_obj or rel in LOGIN_CLIENT_SOURCES else None, warns


def check_warnings(warns, update, baseline=None, header=None):
    """Compara contagens de avisos por (tipo, arquivo) com a linha de base. Retorna 1 se piorou.
    `baseline` e `header` (duas linhas de comentário) servem para outra checagem usar a mesma
    comparação (tools/linux_warning_check.py)."""
    WARN_BASELINE = baseline or globals()["WARN_BASELINE"]
    counts = {}
    for path, _, flag, _ in warns:
        counts[(flag, path)] = counts.get((flag, path), 0) + 1
    lines = header or [f"# Avisos do {CXX} {gcc_major()} acompanhados por tools/mingw_check.py: <quantidade> <tipo> <arquivo>.",
                       "# Regrave com: python3 tools/mingw_check.py --update-warning-baseline"]
    lines += [f"{n} {flag} {path}" for (flag, path), n in sorted(counts.items(), key=lambda kv: (kv[0][1], kv[0][0]))]
    if update:
        WARN_BASELINE.write_text("\n".join(lines) + "\n")
        print(f"{WARN_BASELINE.name} regravada: {len(warns)} avisos em {len(counts)} pares (tipo, arquivo)")
        return 0
    if not WARN_BASELINE.exists():
        print(f"::warning::sem {WARN_BASELINE.name}; avisos não verificados. Conteúdo para gravar:")
        print("::group::" + WARN_BASELINE.name)
        print("\n".join(lines))
        print("::endgroup::")
        return 0
    base = {}
    if WARN_BASELINE.exists():
        for l in WARN_BASELINE.read_text().splitlines():
            if l.strip() and not l.startswith("#"):
                n, flag, path = l.split(" ", 2)
                base[(flag, path)] = int(n)
    status = 0
    for key in sorted(set(counts) | set(base), key=lambda k: (k[1], k[0])):
        flag, path = key
        have, had = counts.get(key, 0), base.get(key, 0)
        if have > had:
            status = 1
            print(f"::error file={path}::{have - had} aviso(s) novo(s) de -W{flag} (linha de base: {had}, agora: {have})")
            for p, line, f, msg in sorted(w for w in warns if w[0] == path and w[2] == flag):
                print(f"    {p}:{line}: {msg} [-W{f}]")
        elif have < had:
            print(f"::notice file={path}::-W{flag} caiu de {had} para {have}; atualize a linha de base (--update-warning-baseline)")
    print(f"avisos acompanhados: {len(warns)} (linha de base: {sum(base.values())})")
    return status


def game_data_args(work):
    """Argumentos do tmproject_characterization_tests (ver tests/CMakeLists.txt): a camada do
    cliente, data/global e a árvore do servidor, montadas de data/ em <work>, em caminhos Z: do wine."""
    layer, tree = work / "client-layer", work / "game-tree"
    for out, cmd in ((layer, ["global_client_data.py", "build", "data/global", str(layer),
                              "--status-url", "http://127.0.0.1/serv00.htm", "--ip", "127.0.0.1"]),
                     (tree, ["global_server_data.py", "build", "data/w2pp", "data/global", str(tree),
                             "--ip", "127.0.0.1", "--no-binaries", "--user", "derust"])):
        if not out.exists():
            r = subprocess.run([sys.executable, str(ROOT / "tools" / cmd[0]), *cmd[1:]], cwd=ROOT,
                               capture_output=True, text=True)
            if r.returncode:
                sys.exit(f"{cmd[0]} build falhou:\n{r.stdout}{r.stderr}")
    return [f"Z:{p.resolve().as_posix()}" for p in (layer, ROOT / "data" / "global", tree)]


def run(cmd, **kw):
    shown = [Path(str(c)).name if str(c).startswith("/") else str(c) for c in cmd]
    print("+", " ".join(shown[:4]), "..." if len(shown) > 8 else "", " ".join(shown[-4:]) if len(shown) > 8 else " ".join(shown[4:]))
    return subprocess.run(cmd, **kw)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--jobs", type=int, default=os.cpu_count() or 2)
    ap.add_argument("--no-wine", action="store_true", help="nao executa os testes no wine")
    ap.add_argument("--keep", help="diretorio de trabalho a manter (padrao: temporario)")
    ap.add_argument("--update-warning-baseline", action="store_true",
                    help=f"regrava {WARN_BASELINE.name} com os avisos atuais")
    args = ap.parse_args()
    sys.stdout.reconfigure(line_buffering=True)

    if not shutil.which(CXX):
        sys.exit(f"{CXX} nao encontrado no PATH")
    inc_root = sysroot_include()

    known = set()
    if KNOWN.exists():
        known = {l.split("#")[0].strip() for l in KNOWN.read_text().splitlines()} - {""}

    # Um módulo é um diretório ou um fonte só (o teste do cliente em tests/).
    files = lambda mod: [ROOT / mod] if (ROOT / mod).is_file() else sorted((ROOT / mod).rglob("*"))
    sources = [f for mod in MODULES for f in files(mod) if f.suffix == ".cpp"]
    work = Path(args.keep) if args.keep else Path(tempfile.mkdtemp(prefix="mingw_check_"))
    (work / "obj").mkdir(parents=True, exist_ok=True)
    shim_dir = work / "shims"
    shim_dir.mkdir(exist_ok=True)
    scan = [f for mod in MODULES for f in files(mod) if f.suffix.lower() in (".h", ".hpp", ".cpp")]
    print("shims:", ", ".join(make_shims(scan, shim_dir, inc_root)) or "nenhum")

    results = {}
    with cf.ThreadPoolExecutor(args.jobs) as ex:
        all_warns = set()
        for rel, ok, errs, obj, warns in ex.map(lambda s: compile_tu(s, work, shim_dir), sources):
            results[rel] = (ok, errs, obj)
            all_warns |= warns

    new_fail = [r for r, (ok, _, _) in results.items() if not ok and r not in known]
    fixed = [r for r, (ok, _, _) in results.items() if ok and r in known]
    stale = sorted(known - set(results))
    total_fail = sum(1 for ok, _, _ in results.values() if not ok)
    print(f"\nTUs: {len(results)} compiladas, {total_fail} falharam ({len(known)} conhecidas)")

    status = 0
    for r in new_fail:
        print(f"::error file={r}::TU nao compila no mingw (fora de {KNOWN.name})")
        for e in results[r][1]:
            print("    " + e.replace(str(ROOT) + "/", ""))
        status = 1
    for r in fixed:
        print(f"::warning file={r}::TU agora compila no mingw: remova de {KNOWN.name}")
    for r in stale:
        print(f"::warning::{r} esta em {KNOWN.name} mas nao existe mais")

    status |= check_warnings(all_warns, args.update_warning_baseline)

    # Biblioteca estática Safe Rust de rede e regras comuns do cliente (services/tmclient-ffi -> tmclient-net + tmclient-common).
    ffi_lib = ROOT / "services" / "target" / "i686-pc-windows-gnu" / "release" / "libtmclient_ffi.a"
    if run(["cargo", "build", "--manifest-path", str(ROOT / "services" / "Cargo.toml"),
            "--release", "--target", "i686-pc-windows-gnu", "-p", "tmclient-ffi", "--locked"]).returncode:
        print("::error::falha ao compilar tmclient-ffi para i686-pc-windows-gnu")
        status = 1

    # Link: o cliente completo (TMProject.exe), os testes do cliente e o LoginClient.exe.
    objs = lambda mod: [str(o) for r, (ok, _, o) in sorted(results.items()) if ok and o and r.startswith(mod + "/")]
    if ffi_lib.exists() and all(results[r][0] for r in results if r.startswith(("client/src/", "client/third_party/imgui/"))):
        client_objs = objs("client/src") + objs("client/third_party/imgui")
        rc_path = ROOT / "client" / "src" / "resources" / "TMProject.rc"
        if rc_path.exists() and shutil.which(WINDRES):
            res_obj = work / "TMProject.res.o"
            if run([WINDRES, f"-I{ROOT / 'client/src'}", f"-I{ROOT / 'client/src/resources'}",
                    f"-I{shim_dir}", str(rc_path), "-O", "coff", "-o", str(res_obj)]).returncode:
                print("::error::falha ao compilar TMProject.rc com windres")
                status = 1
            else:
                client_objs.append(str(res_obj))
        if run([CXX, "-mwindows", "-municode", "-static", "-Wl,--dynamicbase,--nxcompat",
                *client_objs, str(ffi_lib), "-o", work / "TMProject.exe",
                "-ld3d9", "-ld3dx9", "-ldinput8", "-ldsound", "-ldxguid", "-lwininet",
                "-lws2_32", "-limm32", "-lwinmm", "-liphlpapi", "-lstrmiids",
                "-lole32", "-luuid", "-lgdi32", "-luser32", "-lcomctl32", "-ldwmapi",
                "-lntdll", "-luserenv", "-ldbghelp", "-lsynchronization"]).returncode:
            print("::error::falha ao linkar TMProject.exe")
            status = 1
    else:
        print("::error::client/src com falha de compilacao; link do TMProject.exe ignorado")
        status = 1

    linked = ("tests/", "tools/login_client/")
    if ffi_lib.exists() and all(results[r][0] for r in results if r.startswith(linked) or r in LOGIN_CLIENT_SOURCES):
        login = objs("tools/login_client") + [str(results[r][2]) for r in LOGIN_CLIENT_SOURCES]
        if run([CXX, "-static", *login, str(ffi_lib), "-o", work / "LoginClient.exe",
                "-lws2_32", "-lwininet", "-ld3dx9", "-liphlpapi", "-lwinmm",
                "-lntdll", "-luserenv", "-ldbghelp", "-lsynchronization"]).returncode:
            print("::error::falha ao linkar LoginClient")
            status = 1
        # Um executável por fonte de teste (cada um tem seu main), como em tests/CMakeLists.txt.
        for obj in objs("tests"):
            name = Path(obj).name.replace("tests_", "", 1).rsplit(".cpp.o", 1)[0]
            exe = work / f"{name}.exe"
            deps = [str(results[r][2]) for r in CLIENT_TEST_SOURCES]
            if run([CXX, "-static", obj, *deps, str(ffi_lib), "-o", exe,
                    "-lwininet", "-ld3dx9", "-lws2_32", "-lntdll", "-luserenv", "-ldbghelp",
                    "-lsynchronization"]).returncode:
                print(f"::error::falha ao linkar {name}")
                status = 1
            elif not args.no_wine and shutil.which("wine"):
                env = dict(os.environ, WINEDEBUG="-all")
                extra = game_data_args(work) if name == "tmproject_characterization_tests" else []
                r = run(["wine", exe, *extra], env=env, timeout=300)
                if r.returncode:
                    print(f"::error::{name} falhou no wine")
                    status = 1
            elif not args.no_wine:
                print("::warning::wine nao encontrado; testes nao executados")
    else:
        print("::error::tests, tools/login_client ou fontes dos testes do cliente com falha de compilacao; link ignorado")
        status = 1

    print("\nresultado:", "OK" if status == 0 else "FALHOU", f"(trabalho em {work})")
    if not args.keep and status == 0:
        shutil.rmtree(work, ignore_errors=True)
    return status


if __name__ == "__main__":
    sys.exit(main())
