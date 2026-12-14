#!/usr/bin/env python3
"""Bots de carga da B4 (docs/TESTES.md): a pilha inteira do zero, os bots do services/loadbot e as
conferências da aprovação.

Sobe, num diretório de trabalho:
  - a árvore do jogo (tools/global_server_data.py, com DropItem 1, como o server_boot_smoke);
  - um Postgres próprio inicializado com `w2db migrate` (W2Db do server_boot_smoke);
  - as contas dos bots, inventadas (`loadbot prepare` e `w2db import`): LB00000, LB00001...;
  - DBSrv e TMSrv em Rust (services/target/release[-pgo]);
  - um Prometheus (a versão da produção) com as regras de deploy/prometheus/rules/derust.yml, sem
    as de backup e de máquina, lendo os .prom dos servidores e o /metrics do w2db;
e roda o `loadbot run`. No fim: logout de todos, saveall, encerramento limpo e as conferências:
  1. nenhum erro de ASan/UBSan e nenhuma queda;
  2. nenhum alerta da produção disparado;
  3. memória: crescimento abaixo de 5% na última hora (só reprova nas rodadas de 2 h ou mais);
  4. recusas: só as que as corridas provocam de propósito (ALLOWED_REJECTS);
  5. itens: o histórico (item_events) de cada serial bate com os inventários, e o `w2db check`;
  6. o inventário e o gold que cada bot viu no fim batem com o banco.

Uso:
  tools/load_bots.py --bots 30 --minutes 10                       # rodada curta (CI)
  tools/load_bots.py --bots 100 --minutes 240                     # aprovação
  tools/load_bots.py --ramp --bots 1000                           # teto: +100 bots até o TickLento

Sai com 0 se tudo passou. O relatório fica em <trabalho>/relatorio.md (e relatorio.json).
"""

import argparse
import http.server
import json
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import server_boot_smoke as smoke  # noqa: E402

try:
    import yaml  # noqa: E402
except ImportError:  # pragma: no cover
    yaml = None

RULES = ROOT / "deploy" / "prometheus" / "rules" / "derust.yml"
# Os grupos de alertas que valem na máquina de teste: os de backup e de máquina olham coisas que a
# rodada não tem (WAL, backup, disco e memória do host).
RULE_GROUPS = ("derust-servidores", "derust-dados")
DEFAULT_PROMETHEUS = Path.home() / ".cache" / "derust" / "prometheus-2.53.3.linux-amd64" / "prometheus"

# Recusas benignas que não indicam erro do servidor: (handler, motivo) -> explicação. Só estas
# podem aparecer em w2_tmsrv_rejects_total; o PicoDeRecusas local as ignora.
ALLOWED_REJECTS = {
    ("DropItem", "Cant_Drop_Here"): "o chão 3×3 ao redor do bot está todo ocupado (parede ou itens)",
}

# Segundos de TMSrv no ar antes de os bots entrarem: duas voltas do timer de minuto (12 s).
WORLD_WARMUP = 30

SANITIZER = re.compile(r"ERROR: (AddressSanitizer|LeakSanitizer)|runtime error:|SUMMARY: UndefinedBehaviorSanitizer")


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def rss_of(pid):
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            if line.startswith("VmRSS:"):
                return int(line.split()[1]) * 1024
    except OSError:
        pass
    return None


class Exporter:
    """No lugar do node_exporter da produção: serve os .prom de W2_METRICS_DIR (o textfile
    collector) e a memória dos processos da rodada, amostrada a cada 10 s."""

    def __init__(self, metrics_dir):
        self.metrics_dir = metrics_dir
        self.pids = {}
        self.samples = {}  # nome -> [(t, rss)]
        self.lock = threading.Lock()
        exporter = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                body = exporter.render().encode()
                self.send_response(200)
                self.send_header("Content-Type", "text/plain; version=0.0.4")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *a):
                pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.address = f"127.0.0.1:{self.server.server_address[1]}"
        self.stop = threading.Event()
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        threading.Thread(target=self.sample_loop, daemon=True).start()

    def watch(self, name, pid):
        with self.lock:
            self.pids[name] = pid
            self.samples.setdefault(name, [])

    def sample_loop(self):
        while not self.stop.wait(10):
            now = time.time()
            with self.lock:
                for name, pid in self.pids.items():
                    rss = rss_of(pid)
                    if rss is not None:
                        self.samples[name].append((now, rss))

    def render(self):
        out = []
        for f in sorted(self.metrics_dir.glob("*.prom")):
            try:
                out.append(f.read_text(errors="replace"))
            except OSError:
                pass
        out.append("# TYPE derust_load_rss_bytes gauge\n")
        with self.lock:
            for name, s in self.samples.items():
                if s:
                    out.append(f'derust_load_rss_bytes{{proc="{name}"}} {s[-1][1]}\n')
        return "".join(out)

    def close(self):
        self.stop.set()
        self.server.shutdown()


def local_rules(path, allowed):
    """As regras da produção que valem aqui, com o PicoDeRecusas sem as recusas das corridas."""
    data = yaml.safe_load(RULES.read_text())
    groups = [g for g in data["groups"] if g["name"] in RULE_GROUPS]
    if len(groups) != len(RULE_GROUPS):
        raise SystemExit(f"{RULES}: esperava os grupos {RULE_GROUPS}")
    for g in groups:
        for r in g["rules"]:
            if r.get("alert") == "PicoDeRecusas" and allowed:
                skip = " or ".join(f'w2_tmsrv_rejects_total{{handler="{h}",motivo="{m}"}}' for h, m in sorted(allowed))
                r["expr"] = (f"(sum by (handler, motivo) (increase(w2_tmsrv_rejects_total[10m])) "
                             f"unless on (handler, motivo) ({skip})) > 20")
    path.write_text(yaml.safe_dump({"groups": groups}, allow_unicode=True, sort_keys=False))


class Prometheus:
    def __init__(self, exe, work, node, w2db):
        self.work = work
        work.mkdir(parents=True, exist_ok=True)
        local_rules(work / "rules.yml", ALLOWED_REJECTS)
        promtool = Path(exe).with_name("promtool")
        if promtool.exists():
            r = subprocess.run([str(promtool), "check", "rules", str(work / "rules.yml")], capture_output=True, text=True)
            if r.returncode != 0:
                raise SystemExit(f"promtool: regras locais inválidas:\n{r.stdout}{r.stderr}")
        (work / "prometheus.yml").write_text(
            "global:\n  scrape_interval: 15s\n  evaluation_interval: 15s\n"
            "rule_files:\n  - rules.yml\n"
            "scrape_configs:\n"
            f"  - job_name: node\n    static_configs:\n      - targets: ['{node}']\n"
            f"  - job_name: w2db\n    static_configs:\n      - targets: ['{w2db}']\n")
        self.url = f"http://127.0.0.1:{free_port()}"
        self.log = open(work / "prometheus.log", "wb")
        self.proc = subprocess.Popen([str(exe), f"--config.file={work / 'prometheus.yml'}",
                                      f"--storage.tsdb.path={work / 'data'}", "--storage.tsdb.retention.time=2d",
                                      f"--web.listen-address={self.url.split('//')[1]}", "--log.level=warn"],
                                     cwd=work, stdout=self.log, stderr=subprocess.STDOUT)
        end = time.time() + 60
        while True:
            try:
                urllib.request.urlopen(self.url + "/-/ready", timeout=2)
                break
            except OSError:
                if self.proc.poll() is not None or time.time() > end:
                    raise SystemExit(f"Prometheus não subiu (log em {work / 'prometheus.log'})")
                time.sleep(0.5)
        print(f"Prometheus em {self.url}, regras de {', '.join(RULE_GROUPS)}")

    def query(self, q):
        url = self.url + "/api/v1/query?" + urllib.parse.urlencode({"query": q})
        data = json.load(urllib.request.urlopen(url, timeout=20))
        return data["data"]["result"]

    def close(self):
        if self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(20)
            except subprocess.TimeoutExpired:
                self.proc.kill()


def read_prom(path):
    try:
        return smoke.parse_metrics(path.read_text(errors="replace"))
    except OSError:
        return {}


def rejects_of(metrics):
    out = {}
    for k, v in metrics.items():
        m = re.match(r'w2_tmsrv_rejects_total\{handler="([^"]*)",motivo="([^"]*)"\}', k)
        if m and v > 0:
            out[(m.group(1), m.group(2))] = int(v)
    return out


def memory_growth(samples, duration):
    """(crescimento, janela em s) entre o começo e o fim da última hora (ou do último quarto da
    rodada, se ela for curta), pela média de 5 min (ou de 5% da janela) em cada ponta."""
    if len(samples) < 6:
        return None, 0
    t_end = samples[-1][0]
    window = min(3600.0, max(duration / 4, 60.0))
    edge = min(300.0, window * 0.05 + 30)
    first = [r for t, r in samples if t_end - window <= t <= t_end - window + edge]
    last = [r for t, r in samples if t >= t_end - edge]
    if not first or not last:
        return None, window
    a, b = sum(first) / len(first), sum(last) / len(last)
    return (b - a) / a, window


LEDGER = """
WITH last AS (
  SELECT DISTINCT ON (serial) serial, kind, account_id FROM item_events ORDER BY serial, id DESC
)
SELECT 'vivo_mas_destruido', i.serial FROM items i JOIN last l USING (serial)
  WHERE l.kind IN ('destroy', 'delete_character')
UNION ALL
SELECT 'dono_diferente_do_historico', i.serial FROM items i JOIN last l USING (serial)
  WHERE l.account_id IS DISTINCT FROM i.account_id
UNION ALL
SELECT 'sem_historico', i.serial FROM items i
  WHERE NOT EXISTS (SELECT 1 FROM item_events e WHERE e.serial = i.serial)
UNION ALL
SELECT 'sumiu_sem_evento', l.serial FROM last l
  WHERE l.kind NOT IN ('destroy', 'delete_character') AND NOT EXISTS (SELECT 1 FROM items i WHERE i.serial = l.serial)
"""


def check_ledger(db):
    """Cada serial: o último evento do histórico diz se o item existe e de quem é; o inventário
    (items) tem de dizer o mesmo. Devolve (problemas, informações)."""
    problems, info = [], {}
    rows = db.sql(LEDGER)
    kinds = {}
    for kind, serial in rows:
        kinds.setdefault(kind, []).append(serial)
    for kind, serials in sorted(kinds.items()):
        problems.append(f"itens: {len(serials)} com {kind} (seriais {', '.join(serials[:10])})")
    count = lambda q: int(db.sql(q)[0][0])  # noqa: E731
    info["itens"] = count("SELECT count(*) FROM items")
    info["eventos"] = count("SELECT count(*) FROM item_events")
    info["sem_lugar"] = count("SELECT count(*) FROM items WHERE container = 0")
    info["disputados"] = count("SELECT count(*) FROM items WHERE contested_from IS NOT NULL")
    info["suspeitas_de_dupe"] = count("SELECT count(*) FROM item_events WHERE kind = 'dupe_suspect'")
    for kind, n in db.sql("SELECT kind, count(*) FROM item_events GROUP BY kind ORDER BY kind"):
        info[f"eventos_{kind}"] = int(n)
    if info["suspeitas_de_dupe"]:
        problems.append(f"itens: {info['suspeitas_de_dupe']} suspeitas de duplicação no histórico")
    return problems, info


def check_snapshots(db, bots):
    """O inventário, o equipamento e o gold que cada bot viu depois do logout final contra o banco."""
    problems = []
    finals = {f["account"].upper(): f for f in bots.get("final", [])}
    if not finals:
        return ["nenhum bot terminou com o inventário final (logout)"], 0
    rows = db.sql("SELECT a.name_key, i.container, i.slot, i.item_index, i.ef1, i.ev1, i.ef2, i.ev2, i.ef3, i.ev3 "
                  "FROM items i JOIN characters c ON c.id = i.character_id JOIN accounts a ON a.id = c.account_id "
                  "WHERE a.name_key LIKE 'LB%' AND i.container IN (1, 2)")
    db_items = {}
    for acc, cont, slot, *item in rows:
        db_items.setdefault(acc, {})[(int(cont), int(slot))] = tuple(int(x) for x in item)
    coins = {acc: int(c) for acc, c in db.sql(
        "SELECT a.name_key, c.coin FROM characters c JOIN accounts a ON a.id = c.account_id WHERE a.name_key LIKE 'LB%'")}
    bad = 0
    for acc, f in sorted(finals.items()):
        seen = {}
        for cont, key in ((2, "carry"), (1, "equip")):
            for slot, *item in f[key]:
                seen[(cont, slot)] = tuple(item)
        # A vaga 63 (KILL_MARK) é o contador de kills que o TMSrv cria no login e o cliente não vê.
        have = {k: v for k, v in db_items.get(acc, {}).items() if k != (2, 63)}
        seen.pop((2, 63), None)
        diffs = []
        for k in sorted(set(seen) | set(have)):
            if seen.get(k) != have.get(k):
                diffs.append(f"{'inv' if k[0] == 2 else 'equip'}[{k[1]}] bot {seen.get(k)} banco {have.get(k)}")
        if coins.get(acc) != f["coin"]:
            diffs.append(f"gold bot {f['coin']} banco {coins.get(acc)}")
        if diffs:
            bad += 1
            if bad <= 15:
                problems.append(f"{acc}: o bot e o banco discordam: " + "; ".join(diffs[:4]))
    if bad > 15:
        problems.append(f"... e mais {bad - 15} contas")
    return problems, len(finals)


def server_log_counts(tm_dir):
    """As linhas de erro do log do TMSrv por tipo: `err,...` e `cra point` (recusa calada). As
    `etc,...` são registro normal (ataque, quest, saída)."""
    counts = {}
    for f in sorted(tm_dir.glob("Log/TM_*.txt")):
        for line in f.read_text(errors="replace").splitlines():
            m = re.search(r"(?:^|\s)(err,[A-Za-z_ ]+|cra point: +\d+ +type: +\d+)", line)
            if m:
                key = re.sub(r"cra point: +\d+ +", "cra point ", m.group(1)).strip()
                counts[key] = counts.get(key, 0) + 1
    return counts


def sanitizer_errors(paths):
    out = []
    for p in paths:
        if not p.exists():
            continue
        for line in p.read_text(errors="replace").splitlines():
            if SANITIZER.search(line):
                out.append(f"{p.parent.parent.name}/{p.parent.name}/{p.name}: {line.strip()}")
    return out


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace", line_buffering=True)
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--build",
                    help="opcional: diretório de build CMake com game-tree pré-montada")
    ap.add_argument("--tree",
                    help="opcional: diretório game-tree para o loadbot (padrão: a árvore montada em <trabalho>/tree)")
    ap.add_argument("--dbsrv", help="binário do DBSrv (padrão: Rust em services/target/release[-pgo])")
    ap.add_argument("--tmsrv", help="binário do TMSrv (padrão: Rust em services/target/release[-pgo])")
    ap.add_argument("--loadbot", help="binário do loadbot (padrão: Rust em services/target/release[-pgo])")
    ap.add_argument("--bots", type=int, default=30)
    ap.add_argument("--minutes", type=float, default=10)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--login-rate", type=float, default=5, help="logins por segundo na subida (padrão 5)")
    ap.add_argument("--no-races", action="store_true", help="sem as corridas provocadas")
    ap.add_argument("--ramp", action="store_true", help="teto: --ramp-step bots a cada --ramp-interval até o TickLento")
    ap.add_argument("--ramp-step", type=int, default=100)
    ap.add_argument("--ramp-interval", type=float, default=300)
    ap.add_argument("--w2db", default=str(ROOT / "services" / "target" / "release" / "w2db"))
    ap.add_argument("--pg-bin")
    ap.add_argument("--prometheus", default=os.environ.get("DERUST_PROMETHEUS", str(DEFAULT_PROMETHEUS)))
    ap.add_argument("--work", help="diretório de trabalho (apagado e recriado; padrão: temporário, mantido)")
    args = ap.parse_args()
    if yaml is None:
        raise SystemExit("falta o PyYAML (python3-yaml)")

    def default_rust_bin(exe: str) -> Path:
        for profile in ("release-pgo", "release", "debug"):
            cand = ROOT / "services" / "target" / profile / exe
            if cand.is_file():
                return cand
        return ROOT / "services" / "target" / "release" / exe

    build = Path(args.build).resolve() if args.build else None
    dbsrv = Path(args.dbsrv).resolve() if args.dbsrv else default_rust_bin("DBSrv")
    tmsrv = Path(args.tmsrv).resolve() if args.tmsrv else default_rust_bin("TMSrv")
    loadbot = Path(args.loadbot).resolve() if args.loadbot else default_rust_bin("loadbot")
    game_tree = Path(args.tree).resolve() if args.tree else (build / "game-tree" if build else None)
    w2db_exe, prom_exe = Path(args.w2db).resolve(), Path(args.prometheus).expanduser()
    for p in (dbsrv, tmsrv, loadbot, w2db_exe, prom_exe):
        if not p.is_file():
            raise SystemExit(f"falta {p}")
    if game_tree is not None and not (game_tree / "TMSRV" / "Run").is_dir():
        raise SystemExit(f"falta {game_tree} (monte com tools/global_server_data.py build)")
    cmake_cache = build / "CMakeCache.txt" if build else None
    asan = bool(cmake_cache and cmake_cache.is_file() and "-fsanitize" in cmake_cache.read_text(errors="replace"))
    if args.ramp and asan:
        print("aviso: a rampa mede o teto; com ASan o servidor é bem mais lento que o da produção")

    game_host = smoke.local_ips()[0]
    busy = [p for p in (smoke.DB_PORT, smoke.ADMIN_PORT) if smoke.port_open(p)] + \
        [smoke.GAME_PORT] * smoke.port_open(smoke.GAME_PORT, game_host)
    if busy:
        raise SystemExit(f"portas já em uso neste host: {busy}")
    if args.work:
        work = Path(args.work).resolve()
        if work.exists():
            shutil.rmtree(work)
        work.mkdir(parents=True)
    else:
        work = Path(tempfile.mkdtemp(prefix="load_bots_"))
    print(f"trabalho em {work}")
    duration = args.minutes * 60
    if args.ramp:
        duration = (args.bots // max(args.ramp_step, 1) + 1) * args.ramp_interval

    # Os servidores: a árvore com os binários em Rust.
    exe_dir = work / "bin"
    exe_dir.mkdir()
    shutil.copy(dbsrv, exe_dir / "DBSrv")
    shutil.copy(tmsrv, exe_dir / "TMSrv")
    db_dir, tm_dir, _ = smoke.build_tree(work / "tree", exe_dir)
    if game_tree is None:
        game_tree = work / "tree"
    os.environ["ASAN_OPTIONS"] = "detect_leaks=1:halt_on_error=1:print_summary=1"
    os.environ["UBSAN_OPTIONS"] = "print_stacktrace=1:halt_on_error=1"

    host = smoke.LinuxHost(work, False)
    host.metrics_dir = work / "metrics"
    host.metrics_dir.mkdir()
    exporter = Exporter(host.metrics_dir)
    db = prom = bots_proc = None
    servers = []
    problems, info = [], {"bots": args.bots, "minutos": args.minutes, "semente": args.seed,
                          "dbsrv": str(dbsrv), "tmsrv": str(tmsrv), "loadbot": str(loadbot),
                          "asan": asan, "rampa": args.ramp}
    if build is not None:
        info["build"] = str(build)
    t_start = time.time()
    try:
        db = smoke.W2Db(work / "w2db", w2db_exe, smoke.find_pg_bin(args.pg_bin))
        (db_dir / "w2db.txt").write_text(f"{db.url}\n")

        # As contas inventadas dos bots.
        accounts = work / "accounts"
        accounts.mkdir()
        r = subprocess.run([str(loadbot), "prepare", "--tree", str(game_tree), "--run", str(accounts), "--count",
                            str(args.bots), "--seed", str(args.seed)], capture_output=True, text=True)
        if r.returncode != 0:
            raise SystemExit(f"loadbot prepare: {r.stderr or r.stdout}")
        t0 = time.time()
        r = subprocess.run([str(w2db_exe), "import", str(accounts)], capture_output=True, text=True,
                           env=dict(os.environ, DATABASE_URL=db.url, NO_COLOR="1", RUST_LOG="warn"))
        if r.returncode != 0:
            raise SystemExit(f"w2db import: {r.stderr or r.stdout}")
        n = int(db.sql("SELECT count(*) FROM accounts WHERE name_key LIKE 'LB%'")[0][0])
        if n != args.bots:
            raise SystemExit(f"w2db import: {n} contas no banco, esperava {args.bots}")
        print(f"{n} contas de bot importadas no w2db ({time.time() - t0:.0f}s)")

        servers.append(host.start("DBSrv", db_dir, extra_env={"W2DB_METRICS_ADDR": db.metrics_addr}, extra_rw=(db.sock,)))
        problems += smoke.wait_port(smoke.DB_PORT, "127.0.0.1", servers, 120)
        if not problems:
            servers.append(host.start("TMSrv", tm_dir))
            problems += smoke.wait_port(smoke.GAME_PORT, game_host, servers, 180)
        if problems:
            return finish(work, problems, info)
        exporter.watch("DBSrv", servers[0].proc.pid)
        exporter.watch("TMSrv", servers[1].proc.pid)
        # Os mobs e NPCs nascem no timer de minuto do TMSrv (a cada 12 s, o primeiro 12 s depois de
        # subir). Os bots só entram com o mundo povoado; antes, as lojas ainda não têm vendedor.
        tm_metrics = host.metrics_dir / "w2_tmsrv.prom"
        end = time.time() + 120
        while time.time() < end:
            started = read_prom(tm_metrics).get("w2_tmsrv_start_time_seconds", 0)
            if started and time.time() >= started + WORLD_WARMUP:
                break
            time.sleep(1)
        print(f"DBSrv e TMSrv no ar ({game_host}:{smoke.GAME_PORT}), mundo povoado")
        prom = Prometheus(prom_exe, work / "prom", exporter.address, db.metrics_addr)

        # Os bots.
        cmd = [str(loadbot), "run", "--tree", str(game_tree), "--host", game_host, "--port", str(smoke.GAME_PORT),
               "--count", str(args.bots), "--seed", str(args.seed), "--duration", str(duration),
               "--login-rate", str(args.login_rate), "--report", str(work / "bots.json")]
        if args.no_races:
            cmd.append("--no-races")
        if args.ramp:
            cmd += ["--ramp-step", str(args.ramp_step), "--ramp-interval", str(args.ramp_interval)]
        bots_log = open(work / "loadbot.log", "w")
        bots_proc = subprocess.Popen(cmd, stdout=bots_log, stderr=subprocess.STDOUT)
        exporter.watch("loadbot", bots_proc.pid)
        t_bots = time.time()
        print(f"loadbot: {args.bots} bots por {duration / 60:.0f} min (log em {work / 'loadbot.log'})")
        slow_since, ceiling = None, None
        next_print = time.time() + 60
        while bots_proc.poll() is None:
            time.sleep(5)
            dead = [s.name for s in servers if s.proc.poll() is not None]
            if dead:
                problems.append(f"{', '.join(dead)} caiu durante a rodada")
                bots_proc.send_signal(signal.SIGTERM)
                break
            tm = read_prom(host.metrics_dir / "w2_tmsrv.prom")
            tick, online = tm.get("w2_tmsrv_tick_seconds_max", 0), int(tm.get("w2_tmsrv_users_online", 0))
            if args.ramp:
                # O TickLento da produção: tick acima de 250 ms por 2 minutos.
                if tick > 0.25:
                    slow_since = slow_since or time.time()
                    if time.time() - slow_since >= 120 and ceiling is None:
                        ceiling = online
                        print(f"rampa: TickLento com {online} jogadores online (tick {tick * 1000:.0f} ms)")
                        bots_proc.send_signal(signal.SIGTERM)
                else:
                    slow_since = None
            if time.time() >= next_print:
                next_print = time.time() + 60
                mem = {k: v[-1][1] // 2**20 for k, v in exporter.samples.items() if v}
                print(f"{(time.time() - t_bots) / 60:5.1f} min: {online} online, tick máx {tick * 1000:.0f} ms, "
                      f"memória MiB {mem}")
        bots_proc.wait()
        info["duracao_s"] = round(time.time() - t_bots)
        if args.ramp:
            info["teto_online"] = ceiling
        if bots_proc.returncode != 0:
            problems.append(f"loadbot saiu com {bots_proc.returncode}")

        # Os alertas: espera a última gravação dos .prom e uma avaliação das regras.
        time.sleep(35)
        span = int(time.time() - t_bots) + 60
        fired = sorted({r["metric"].get("alertname", "?") for r in prom.query(
            f'max_over_time(ALERTS{{alertstate="firing"}}[{span}s])')})
        info["alertas"] = fired
        if args.ramp:
            fired = [a for a in fired if a != "TickLento"]
        problems += [f"alerta disparado: {a}" for a in fired]
        tick_max = prom.query(f"max_over_time(w2_tmsrv_tick_seconds_max[{span}s])")
        info["tick_max_ms"] = round(float(tick_max[0]["value"][1]) * 1000) if tick_max else None
        online_max = prom.query(f"max_over_time(w2_tmsrv_users_online[{span}s])")
        info["online_max"] = int(float(online_max[0]["value"][1])) if online_max else None

        # Recusas.
        rejects = rejects_of(read_prom(host.metrics_dir / "w2_tmsrv.prom"))
        info["recusas"] = {f"{h}/{m}": n for (h, m), n in sorted(rejects.items())}
        for (h, m), n in sorted(rejects.items()):
            if (h, m) not in ALLOWED_REJECTS:
                problems.append(f"recusa fora das corridas: {h}/{m} ({n}x)")

        # Grava tudo e encerra limpo.
        fifo = tm_dir / "control.fifo"
        if fifo.exists() and servers[1].proc.poll() is None:
            with open(fifo, "w") as f:
                f.write("saveall\n")
            time.sleep(10)
        problems += [p for s in servers for p in s.problems()]
        problems += host.stop(servers, graceful=True)
        servers = []
        problems += sanitizer_errors([db_dir / "stderr.log", tm_dir / "stderr.log"])

        # Memória.
        for name in ("TMSrv", "DBSrv"):
            g, window = memory_growth(exporter.samples.get(name, []), info["duracao_s"])
            if g is None:
                continue
            info[f"memoria_{name}"] = f"{g * 100:+.1f}% em {window / 60:.0f} min"
            if g > 0.05:
                msg = f"memória do {name} cresceu {g * 100:.1f}% nos últimos {window / 60:.0f} min"
                if info["duracao_s"] >= 2 * 3600:
                    problems.append(msg)
                else:
                    print(f"aviso: {msg} (rodada curta, não reprova)")

        # Itens e o que os bots viram.
        p, ledger = check_ledger(db)
        problems += p
        info["itens"] = ledger
        problems += db.problems()
        problems += db.check()
        bots = json.loads((work / "bots.json").read_text()) if (work / "bots.json").exists() else {}
        p, n_snap = check_snapshots(db, bots)
        problems += p
        info["bots_com_inventario_final"] = n_snap
        info["bots"] = bots.get("bots", args.bots)
        info["acoes"] = bots.get("count", {})
        info["corridas"] = bots.get("races", {})
        info["recusas_vistas_pelos_bots"] = bots.get("refusals", {})
        info["log_do_tmsrv"] = server_log_counts(tm_dir)
        info["notas_dos_bots"] = bots.get("notes", [])[:60]
    finally:
        if bots_proc is not None and bots_proc.poll() is None:
            bots_proc.kill()
        if servers:
            host.stop(servers, graceful=False)
        if prom is not None:
            prom.close()
        if db is not None:
            db.close()
        exporter.close()
        host.close()
    info["memoria_amostras"] = {k: [(round(t - t_start), r) for t, r in v[::6]] for k, v in exporter.samples.items()}
    return finish(work, problems, info)


def finish(work, problems, info):
    info["problemas"] = problems
    (work / "relatorio.json").write_text(json.dumps(info, indent=2, ensure_ascii=False))
    lines = [f"# Rodada de carga ({time.strftime('%Y-%m-%d %H:%M')})", ""]
    for k in ("bots", "minutos", "duracao_s", "semente", "build", "dbsrv", "tmsrv", "loadbot", "asan", "rampa",
              "teto_online", "online_max", "tick_max_ms", "alertas", "memoria_TMSrv", "memoria_DBSrv", "memoria_w2db",
              "bots_com_inventario_final"):
        if k in info:
            lines.append(f"- **{k}:** {info[k]}")
    for k in ("acoes", "corridas", "recusas", "recusas_vistas_pelos_bots", "itens", "log_do_tmsrv"):
        if info.get(k):
            lines += ["", f"## {k}", "", "| | |", "|---|---|"]
            lines += [f"| {a} | {b} |" for a, b in sorted(info[k].items())]
    lines += ["", "## Problemas", ""] + ([f"- {p}" for p in problems] or ["Nenhum."])
    if info.get("notas_dos_bots"):
        lines += ["", "## Notas dos bots", ""] + [f"- {n}" for n in info["notas_dos_bots"]]
    (work / "relatorio.md").write_text("\n".join(lines) + "\n")
    print()
    for k in ("online_max", "tick_max_ms", "alertas", "teto_online", "memoria_TMSrv", "bots_com_inventario_final"):
        if k in info:
            print(f"{k}: {info[k]}")
    if info.get("acoes"):
        a = info["acoes"]
        print("ações: " + ", ".join(f"{k} {a[k]}" for k in ("logins", "kills", "deaths", "buys", "trades", "parties",
                                                             "pickups", "combine_odin", "refines", "relogs")
                                     if k in a))
    if info.get("corridas"):
        print("corridas: " + ", ".join(f"{k} {v}" for k, v in sorted(info["corridas"].items())))
    if problems:
        for p in problems:
            print(f"::error::{p}")
        print(f"resultado: FALHA (relatório em {work / 'relatorio.md'})")
        return 1
    print(f"resultado: OK (relatório em {work / 'relatorio.md'})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
