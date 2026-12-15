#!/usr/bin/env python3
"""Deploy em 1 comando do Derust (cliente Web WebGPU/WASM, ws-bridge, servidores Rust e Grafana)
para a VPS de produção.

Exemplos de uso:
  python3 tools/deploy_prod.py                    # Compila e publica cliente Web + ws-bridge (padrão)
  python3 tools/deploy_prod.py --web --skip-build # Publica web/ + TMProject.{js,wasm} + ws-bridge já compilados
  python3 tools/deploy_prod.py --tmsrv            # Compila e atualiza TMSrv (faz backup e recusa se houver jogadores)
  python3 tools/deploy_prod.py --grafana          # Atualiza o dashboard do Grafana na VPS
  python3 tools/deploy_prod.py --assets           # Sincroniza assets do cliente Web
  python3 tools/deploy_prod.py --all              # Compila e publica Web + servidores + Grafana
  python3 tools/deploy_prod.py --dry-run --all    # Mostra os passos sem alterar nada na VPS
"""

import argparse
import datetime as dt
import os
import shlex
import shutil
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_HOST = "noskan@189.24.28.31"
DEFAULT_URL = "https://derust.noskan.org"
DEFAULT_REMOTE_ROOT = "/srv/derust"
DEFAULT_EMSDK = Path.home() / ".local/emsdk/emsdk_env.sh"

# (chave CLI, pacote cargo, nome do binário, caminho destino na VPS, unit systemd ou None para CLI, checa jogadores online?)
SERVER_SPECS = [
    ("tmsrv", "tmsrv", "TMSrv", "TMSRV/Run/TMSrv", "w2-tmsrv.service", True),
    ("dbsrv", "dbsrv", "DBSrv", "DBSRV/Run/DBSrv", "w2-dbsrv.service", True),
    ("w2db", "w2db", "w2db", "W2DB/w2db", None, False),
    ("w2gm", "w2gm", "w2gm", "W2GM/w2gm", "w2-w2gm.service", False),
]

ASSET_EXCLUDES = [
    "*.exe",
    "*.dll",
    "*.pdb",
    "*.avi",
    "*.log",
    "QolLootFilter.cfg",
    "launcher.cfg",
]


def run(cmd, *, cwd=None, shell=False, dry_run=False, capture=False, env=None):
    pretty = cmd if isinstance(cmd, str) else " ".join(shlex.quote(str(c)) for c in cmd)
    print(f"+ {pretty}", flush=True)
    if dry_run:
        return ""
    res = subprocess.run(
        cmd,
        cwd=cwd,
        shell=shell,
        executable="/bin/bash" if shell else None,
        check=True,
        text=True,
        capture_output=capture,
        env=env,
    )
    return res.stdout if capture else ""


def ssh(host, script, *, dry_run=False, capture=False):
    return run(
        ["ssh", "-o", "BatchMode=yes", host, script],
        dry_run=dry_run,
        capture=capture,
    )


def build_wasm(jobs, emsdk_env, dry_run):
    build_dir = ROOT / "build/wasm-webgpu"
    if not build_dir.is_dir():
        sys.exit(f"ERRO: diretório {build_dir} não existe; rode o configure Emscripten antes (docs/WEBGPU_BROWSER_PORT.md)")
    cmd = f"source {shlex.quote(str(emsdk_env))} >/dev/null 2>&1 && cmake --build {shlex.quote(str(build_dir))} --target TMProject -j {jobs}"
    run(cmd, cwd=ROOT, shell=True, dry_run=dry_run)


def build_rust(bins, jobs, dry_run):
    if not bins:
        return
    cmd = ["cargo", "build", "--release", "--locked", "-j", str(jobs)]
    for pkg, bin_name in bins:
        cmd += ["-p", pkg, "--bin", bin_name]
    env = dict(os.environ)
    env.setdefault("SQLX_OFFLINE", "true")
    run(cmd, cwd=ROOT / "services", dry_run=dry_run, env=env)


def check_online_players(host, remote_root, force, dry_run):
    if force or dry_run:
        return
    out = ssh(
        host,
        f"head -n 1 {shlex.quote(remote_root)}/Common/status/serv00.htm 2>/dev/null || echo 0",
        capture=True,
    ).strip()
    try:
        online = int(out)
    except ValueError:
        online = 0
    if online > 0:
        sys.exit(
            f"ABORTADO: há {online} jogador(es) online em serv00.htm. "
            "Espere esvaziar ou passe --force se quiser reiniciar mesmo assim."
        )


def verify_http(url, dry_run):
    if dry_run:
        print(f"+ [dry-run] validar GET {url}/healthz (200), / (200), /metrics (403), /gm (200/303)")
        return
    checks = [
        ("/", {200}),
        ("/jogar", {200}),
        ("/mercado", {200}),
        ("/ranking", {200}),
        ("/conta", {200}),
        ("/privacidade", {200}),
        ("/termos", {200}),
        ("/api/public/status", {200}),
        ("/healthz", {200}),
        ("/metrics", {403}),
        ("/gm", {200, 302, 303}),
        ("/status/serv00.htm", {200}),
    ]
    for path, expected in checks:
        full = url.rstrip("/") + path
        req = urllib.request.Request(full, method="GET")
        try:
            with urllib.request.urlopen(req, timeout=10) as resp:
                code = resp.status
                body = resp.read(256).decode("utf-8", "replace").strip() if path == "/healthz" else ""
        except urllib.error.HTTPError as e:
            code = e.code
            body = ""
        if code not in expected:
            sys.exit(f"ERRO pós-deploy: GET {full} retornou HTTP {code} (esperado {sorted(expected)})")
        extra = f" ({body})" if body else ""
        print(f"  OK {full} -> HTTP {code}{extra}")


def main():
    ap = argparse.ArgumentParser(description="Deploy em 1 comando do Derust para a VPS de produção.")
    ap.add_argument("--host", default=DEFAULT_HOST, help=f"alvo SSH (padrão: {DEFAULT_HOST})")
    ap.add_argument("--url", default=DEFAULT_URL, help=f"URL pública para verificação (padrão: {DEFAULT_URL})")
    ap.add_argument("--remote-root", default=DEFAULT_REMOTE_ROOT, help=f"raiz na VPS (padrão: {DEFAULT_REMOTE_ROOT})")
    ap.add_argument("--emsdk", default=str(DEFAULT_EMSDK), help="caminho do emsdk_env.sh")
    ap.add_argument("-j", "--jobs", type=int, default=4, help="paralelismo de compilação (padrão: 4)")
    ap.add_argument("--web", action="store_true", help="compila e publica web/, TMProject.{js,wasm} e ws-bridge")
    ap.add_argument("--assets", action="store_true", help="sincroniza build/derust-cliente/Derust -> WebClient/assets")
    ap.add_argument("--tmsrv", action="store_true", help="compila e atualiza TMSrv")
    ap.add_argument("--dbsrv", action="store_true", help="compila e atualiza DBSrv")
    ap.add_argument("--w2db", action="store_true", help="compila e atualiza w2db")
    ap.add_argument("--w2gm", action="store_true", help="compila e atualiza w2gm")
    ap.add_argument("--servers", action="store_true", help="atualiza todos os servidores (TMSrv, DBSrv, w2db, w2gm)")
    ap.add_argument("--grafana", action="store_true", help="atualiza o dashboard do Grafana na VPS")
    ap.add_argument("--all", action="store_true", help="equivale a --web --servers --grafana")
    ap.add_argument("--skip-build", action="store_true", help="pula compilação local e envia artefatos existentes")
    ap.add_argument("--force", action="store_true", help="permite reiniciar TMSrv/DBSrv mesmo com jogadores online")
    ap.add_argument("--dry-run", action="store_true", help="imprime comandos sem alterar nada")
    args = ap.parse_args()

    if args.all:
        args.web = True
        args.servers = True
        args.grafana = True
    if args.servers:
        args.tmsrv = args.dbsrv = args.w2db = args.w2gm = True

    selected_servers = [s for s in SERVER_SPECS if getattr(args, s[0])]
    if not (args.web or args.assets or selected_servers or args.grafana):
        args.web = True

    # 1. Compilação local
    if not args.skip_build:
        if args.web:
            build_wasm(args.jobs, Path(args.emsdk), args.dry_run)
        rust_bins = []
        if args.web:
            rust_bins.append(("ws-bridge", "ws-bridge"))
        for _, pkg, bin_name, _, _, _ in selected_servers:
            rust_bins.append((pkg, bin_name))
        build_rust(rust_bins, args.jobs, args.dry_run)

    # 2. Guarda de jogadores online para reinícios críticos
    if any(spec[5] for spec in selected_servers):
        check_online_players(args.host, args.remote_root, args.force, args.dry_run)

    ts = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%d-%H%M%S")
    remote_root = args.remote_root.rstrip("/")
    restart_ws_bridge = False

    # 3. Upload do cliente Web + ws-bridge
    if args.web:
        node_bin = shutil.which("node")
        if node_bin:
            run([node_bin, "--check", str(ROOT / "web/shell.js")], dry_run=args.dry_run)
        elif Path(args.emsdk).is_file():
            run(
                f"source {shlex.quote(str(args.emsdk))} >/dev/null 2>&1 && node --check {shlex.quote(str(ROOT / 'web/shell.js'))}",
                cwd=ROOT,
                shell=True,
                dry_run=args.dry_run,
            )
        run(
            ["rsync", "-az", "--delete", "--rsync-path=sudo -n rsync",
             f"{ROOT / 'web'}/", f"{args.host}:{remote_root}/WebClient/web/"],
            dry_run=args.dry_run,
        )
        run(
            ["rsync", "-az", "--delete", "--rsync-path=sudo -n rsync",
             str(ROOT / "build/wasm-webgpu/client/TMProject.js"),
             str(ROOT / "build/wasm-webgpu/client/TMProject.wasm"),
             f"{args.host}:{remote_root}/WebClient/dist/"],
            dry_run=args.dry_run,
        )
        run(
            ["rsync", "-az", str(ROOT / "services/target/release/ws-bridge"),
             f"{args.host}:/tmp/derust-ws-bridge.{ts}"],
            dry_run=args.dry_run,
        )
        restart_ws_bridge = True

    # 4. Upload opcional de assets do cliente
    if args.assets:
        assets_dir = ROOT / "build/derust-cliente/Derust"
        if not assets_dir.is_dir():
            sys.exit(f"ERRO: pasta de assets {assets_dir} não encontrada")
        cmd = ["rsync", "-az", "--delete", "--info=stats2", "--rsync-path=sudo -n rsync"]
        for pat in ASSET_EXCLUDES:
            cmd += ["--exclude", pat]
        cmd += [f"{assets_dir}/", f"{args.host}:{remote_root}/WebClient/assets/"]
        run(cmd, dry_run=args.dry_run)
        restart_ws_bridge = True

    # 5. Staging dos binários de servidor selecionados
    for _, _, bin_name, _, _, _ in selected_servers:
        local_bin = ROOT / "services/target/release" / bin_name
        if not args.dry_run and not local_bin.is_file():
            sys.exit(f"ERRO: binário não encontrado: {local_bin}")
        run(
            ["rsync", "-az", str(local_bin), f"{args.host}:/tmp/derust-{bin_name}.{ts}"],
            dry_run=args.dry_run,
        )

    # 6. Upload opcional do dashboard Grafana
    if args.grafana:
        run(["python3", str(ROOT / "tools/ops_check.py")], dry_run=args.dry_run)
        run(
            ["rsync", "-az", str(ROOT / "deploy/grafana/dashboards/derust.json"),
             f"{args.host}:/tmp/derust-grafana.{ts}.json"],
            dry_run=args.dry_run,
        )

    # 7. Aplicação atômica + backup de rollback + restart na VPS
    remote_cmds = ["set -euo pipefail"]
    if selected_servers:
        bk = f"{remote_root}/backup-deploy-{ts}"
        remote_cmds.append(f"sudo -n install -d -o derust -g derust -m 0755 {shlex.quote(bk)}")
        for _, _, bin_name, rel_dst, unit, _ in selected_servers:
            dst = f"{remote_root}/{rel_dst}"
            stage = f"/tmp/derust-{bin_name}.{ts}"
            remote_cmds.append(
                f"if [ -f {shlex.quote(dst)} ]; then sudo -n cp -a {shlex.quote(dst)} {shlex.quote(bk + '/' + bin_name)}; fi"
            )
            if unit:
                remote_cmds.append(f"sudo -n systemctl stop {shlex.quote(unit)}")
            remote_cmds += [
                f"sudo -n install -o derust -g derust -m 0755 {shlex.quote(stage)} {shlex.quote(dst)}",
                f"rm -f {shlex.quote(stage)}",
            ]
            if unit:
                remote_cmds.append(f"sudo -n systemctl start {shlex.quote(unit)}")

    if restart_ws_bridge:
        remote_cmds.append(f"sudo -n chown -R derust:derust {shlex.quote(remote_root + '/WebClient/web')} {shlex.quote(remote_root + '/WebClient/dist')}")
        if args.assets:
            remote_cmds.append(f"sudo -n chown -R derust:derust {shlex.quote(remote_root + '/WebClient/assets')}")
        if args.web:
            stage = f"/tmp/derust-ws-bridge.{ts}"
            remote_cmds += [
                "sudo -n systemctl stop w2-ws-bridge.service",
                f"sudo -n install -o derust -g derust -m 0755 {shlex.quote(stage)} {shlex.quote(remote_root + '/WebClient/ws-bridge')}",
                f"rm -f {shlex.quote(stage)}",
                "sudo -n systemctl start w2-ws-bridge.service",
            ]
        else:
            remote_cmds.append("sudo -n systemctl restart w2-ws-bridge.service")

    if args.grafana:
        stage = f"/tmp/derust-grafana.{ts}.json"
        remote_cmds += [
            f"sudo -n install -o grafana -g grafana -m 0644 {shlex.quote(stage)} /var/lib/grafana/dashboards/derust/derust.json",
            f"rm -f {shlex.quote(stage)}",
            "sudo -n systemctl restart grafana-server.service",
        ]

    units_to_check = ["w2-ws-bridge.service", "w2-tmsrv.service", "w2-dbsrv.service", "w2-w2gm.service", "caddy.service"]
    if args.grafana:
        units_to_check.append("grafana-server.service")
    remote_cmds.append("sleep 2")
    remote_cmds.append("sudo -n systemctl is-active " + " ".join(units_to_check))

    ssh(args.host, "\n".join(remote_cmds), dry_run=args.dry_run)

    # 8. Validação HTTP pós-deploy
    print("Verificando endpoints públicos...")
    verify_http(args.url, args.dry_run)
    print("Deploy concluído com sucesso!")


if __name__ == "__main__":
    main()
