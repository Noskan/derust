#!/usr/bin/env python3
"""Teste de partida dos servidores Linux (DBSrv + TMSrv), com os dados reais do jogo.

Monta a árvore da produção com `tools/global_server_data.py build` a partir de data/ (W2PP +
WYD Global, importados por tools/import_game_data.py): o mesmo itemlist.csv, SkillData.csv,
BaseMob, npc, NPCGener.txt, mapas e Settings que o VPS usa. A única mudança é o `DropItem 1` no
gameconfig.txt, para o LoginClient conferir soltar e pegar item no chão.

O que confere:
  1. O DBSrv sobe e escuta na porta DB_PORT (7514).
  2. O TMSrv carrega os dados, conecta no DBSrv e escuta na GAME_PORT (8281). O TMSrv só
     chega ao `StartListen` depois de conectar no DBSrv, então a porta aberta prova a conexão.
  3. Uma conexão TCP de fora é aceita e fechada nas duas portas.
  4. Os dois continuam vivos por alguns segundos, com os timers (ProcessSecTimer/MinTimer)
     rodando.
  5. Nenhum dos dois abre MessageBox nem sofre exceção não tratada. Toda caixa de erro do
     boot é uma MessageBox.

Com o LoginClient.exe (tools/login_client, montado com os fontes do cliente) no mesmo diretório,
confere também o login e uma sessão curta de jogo de ponta a ponta:
  6. Duas contas são criadas pelo caminho do próprio DBSrv (arquivos em Common/ImportUser, que o
     ProcessSecTimer importa e apaga).
  7. O LoginClient entra na primeira conta, define a senha numérica, cria um personagem, cria e
     apaga outro e entra no jogo; depois entra com a segunda conta perto do primeiro. Os valores
     do personagem vêm do BaseMob real da classe, que o teste copia para o diretório do
     LoginClient (BaseMob/<classe>).
  8. Com os dois no jogo: cada um vê o outro, chat, movimento (inclusive para uma casa ocupada),
     soltar e pegar item, troca de posição (recusada nas grades das bolsas, que o personagem novo
     não tem), uso de poção, saída e volta do personagem com o inventário gravado pelo DBSrv, e o
     abate de um Porco do Campo de Treino, com a EXP. Cada resposta é conferida no layout do
     cliente (ver o cabeçalho de tools/login_client/LoginClient.cpp).

Não cobre lojas nem as falas dos NPCs (o cenário de cada handler é o tests/scenario de docs/TESTES.md).

Antes, um autoteste sobe o DBSrv sem o SkillData.csv e exige que a MessageBox seja vista:
garante que o detector funciona na plataforma em uso (desligue com --no-self-test).

Os servidores são os binários ELF do build CMake no Linux, executados direto. Os comandos do
menu da janela vão pelo FIFO de controle (`control.fifo`), conferindo o eco de cada um. Um
alerta (ServerAlert, a antiga MessageBox) escreve "[título] texto" no stderr, que vai para
<dir>/stderr.log; o encerramento é por SIGTERM, que o laço de eventos entrega como o pedido de
fechar a janela. O LoginClient.exe roda no wine (32 bits, num prefixo próprio, dentro do diretório de trabalho, e
num Xvfb próprio): é um cliente Windows contra servidores Linux.

Com --w2db (o binário CLI de services/w2db), as contas ficam no Postgres em vez de ./account: o
teste sobe um cluster Postgres próprio (initdb no diretório de trabalho, só Unix socket), aplica
as migrações com `w2db migrate` e aponta o DBSrv diretamente para o Postgres (w2db.txt +
W2DB_METRICS_ADDR). Com --w2gm (opcional), sobe também o `w2gm serve` para conferir o envio dos
relatos `/bug` ao webhook falso do Discord. Confere também, no banco:
  9. As contas e os personagens criados pelo caminho do jogo, sem senha em claro, e os itens de
     cada um com serial e evento de criação.
 10. A troca de mão dupla do LoginClient pelo serial: a arma de reserva (Carry[0]) criada em cada
     conta está na outra.
Com --forced-dupe (TMSrv Rust com `--features test-hooks`, ou C++ legado com `DERUST_TEST_HOOKS`), o LoginClient força uma duplicação numa
segunda troca (/w2dupe: A dá a B a pilha de poções e fica com uma cópia), e o teste exige que o
w2db acuse o serial repetido (evento dupe_suspect) e que o DBSrv avise o operador.

Operação (docs/OPS.md), conferida em todo teste com o LoginClient:
 11. O /bug do LoginClient (passo 17) chega ao log do TMSrv e do DBSrv; com --w2db, a linha de
     bug_reports e o post no webhook falso do Discord (um servidor HTTP do teste), sem menção.
 12. As métricas que o TMSrv e o DBSrv gravam em W2_METRICS_DIR (w2_tmsrv.prom, w2_dbsrv.prom),
     e, com --w2db, o /metrics do w2db (a suspeita de duplicação contada, com --forced-dupe).
 13. Com --w2db, o `w2db check` no banco do teste no fim.

Painel de GM (docs/GM.md), com --w2db:
 14. As sessões do DBSrv: ResetSessions na subida, SetSession na entrada e na saída de cada conta,
     e nenhuma conta marcada no jogo depois que o LoginClient sai.
 15. A conta bloqueada pelo GM (banned_until): o LoginClient no modo `banned` recebe a mensagem de
     conta bloqueada e a conexão fechada, sem o 0x10A, e o DBSrv conta o login recusado.

Com --sandbox, DBSrv, TMSrv e o w2db rodam cada um numa unidade transitória do systemd
(systemd-run), com o mesmo isolamento das unidades de produção (tools/linux_deploy.py HARDENING)
e só a árvore do teste gravável: `user` usa o gerenciador do usuário (com PrivateUsers=, para os
namespaces de montagem), `system` usa o do sistema por sudo (o CI), com User= o usuário atual.

Uso: python3 tools/server_boot_smoke.py <dir com DBSrv e TMSrv> [--dbsrv BIN] [--tmsrv BIN] [--keep DIR]
       [--settle S] [--login-client EXE] [--require-login]
       [--w2db EXE [--pg-bin DIR] [--forced-dupe]] [--sandbox user|system]
"""

import argparse
import contextlib
import http.server
import json
import os
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import global_server_data  # noqa: E402  (build: a árvore da produção a partir de data/)
import import_game_data  # noqa: E402  (check: data/ confere com o MANIFEST)
import linux_deploy  # noqa: E402  (HARDENING: o isolamento das unidades de produção)
import w2_bin_csv  # noqa: E402
DATA = ROOT / "data"

DB_PORT = 7514      # server/common/Basedef.h
ADMIN_PORT = 8895   # server/common/Basedef.h
GAME_PORT = 8281    # server/common/Basedef.h
BASE_CLASSES = ("TK", "FM", "BM", "HT")  # ordem de g_pBaseSet no DBSrv

# Contas e personagens do teste de login (inventados: conta não é dado de jogo): A faz o login completo; B entra perto de A para o
# teste de jogo. As duas usam a mesma senha e a mesma senha numérica.
LOGIN_ACCOUNT, LOGIN_PASSWORD, LOGIN_NUMERIC = "derust", "senha123", "1234"


# O ambiente que vai para dentro da unidade transitória (o resto do ambiente do teste fica de fora,
# como numa unidade de verdade).
SANDBOX_ENV = re.compile(r"^(W2_|W2DB_|ASAN_|UBSAN_|LSAN_|DATABASE_URL$|RUST_LOG$|NO_COLOR$|DERUST_)")


class SandboxProc:
    """Como um Popen, mas o processo roda numa unidade transitória (systemd-run --wait --pipe), com
    as propriedades de isolamento das unidades de produção. Os sinais vão por `systemctl kill`:
    um SIGTERM no systemd-run só derrubaria o cliente e deixaria a unidade no ar."""

    seq = 0

    def __init__(self, mode, argv, cwd, env, rw_paths, stdout, stderr):
        SandboxProc.seq += 1
        self.unit = f"w2smoke-{os.getpid()}-{SandboxProc.seq}-{Path(argv[0]).name}.service"
        if mode == "user":
            self.ctl = ["systemctl", "--user"]
            cmd = ["systemd-run", "--user"]
            extra = ["PrivateUsers=yes"]
        else:
            self.ctl = ["sudo", "-n", "systemctl"]
            cmd = ["sudo", "-n", "systemd-run"]
            extra = [f"User={os.getuid()}", f"Group={os.getgid()}"]
        # O trabalho do teste (e os sockets do w2db e do Postgres) pode estar em /tmp.
        props = [h for h in linux_deploy.HARDENING if not h.startswith("PrivateTmp=")] + extra
        props.append("ReadWritePaths=" + " ".join(str(x) for x in rw_paths if Path(x).exists()))
        cmd += ["--quiet", "--wait", "--pipe", "--collect", f"--unit={self.unit}", f"--working-directory={cwd}"]
        cmd += [f"--property={x}" for x in props]
        cmd += [f"--setenv={k}={v}" for k, v in sorted(env.items()) if SANDBOX_ENV.match(k)]
        self.proc = subprocess.Popen(cmd + ["--", *map(str, argv)], stdin=subprocess.DEVNULL, stdout=stdout,
                                     stderr=stderr)

    @property
    def returncode(self):
        return self.proc.returncode

    def poll(self):
        return self.proc.poll()

    def wait(self, timeout=None):
        return self.proc.wait(timeout)

    def send_signal(self, sig):
        subprocess.run(self.ctl + ["kill", f"--signal={int(sig)}", "--kill-whom=main", self.unit],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def kill(self):
        subprocess.run(self.ctl + ["stop", self.unit], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if self.proc.poll() is None:
            self.proc.kill()


def spawn(sandbox, argv, cwd, env, rw_paths, stdout, stderr):
    if sandbox:
        return SandboxProc(sandbox, argv, cwd, env, rw_paths, stdout, stderr)
    return subprocess.Popen([str(a) for a in argv], cwd=cwd, stdout=stdout, stderr=stderr, env=env)
LOGIN_CHAR, LOGIN_CLASS = "Heroi", 1
LOGIN_ACCOUNT_B, LOGIN_CHAR_B, LOGIN_CLASS_B = "derust2", "Parceiro", 2
# O /bug do passo 17 do LoginClient (kBugText em tools/login_client/LoginClient.cpp).
BUG_TEXT = "smoke: a porta do castelo nao abre @everyone"

def local_ips():
    """Endereços IPv4 do host na ordem do getaddrinfo, que é o que DBSrv e TMSrv comparam
    com o serverlist.txt (DBSrv: getaddrinfo(gethostname()); TMSrv: LocalIP.txt)."""
    try:
        infos = socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET)
    except socket.gaierror:
        infos = []
    ips = []
    for info in infos:
        ip = info[4][0]
        if ip not in ips:
            ips.append(ip)
    return ips or ["127.0.0.1"]


# Os itens do BaseMob real que o LoginClient usa (kWeaponPos/kPotionPos/kPotion em
# tools/login_client/LoginClient.cpp): a arma de reserva da classe em Carry[0], diferente entre a
# classe de A e a de B, e a Healing_Potion(S) em Carry[1].
CARRY_WEAPON, CARRY_POTION, POTION = 0, 1, 400


def base_mob_carry(db, cls):
    """sIndex de Carry[0..63] do BaseMob da classe `cls` (índice em BASE_CLASSES)."""
    raw = (db / "BaseMob" / BASE_CLASSES[cls]).read_bytes()
    return struct.unpack_from("<" + "h6x" * 64, raw, 268)


def build_tree(work, exe_dir, dbsrv_bin=None, tmsrv_bin=None):
    """Monta a árvore da produção, <work>/{Common,DBSRV/Run,TMSRV/Run} (os servidores abrem
    ../../Common e ../../<outro>/Run), com tools/global_server_data.py a partir de data/.
    Sem exe_dir, não copia os servidores (tools/fuzz_tmsrv.py usa só os dados)."""
    problems = import_game_data.check(DATA)
    if problems:
        raise SystemExit("data/ não confere com o MANIFEST (tools/import_game_data.py check):\n  "
                         + "\n  ".join(problems[:20]))
    ips = local_ips()[:global_server_data.MAX_SERVERGROUP]
    log = work.parent / f"{work.name}-build.log"
    with open(log, "w", encoding="utf-8") as f, contextlib.redirect_stdout(f):
        global_server_data.build(DATA / "w2pp", DATA / "global", work, ips, no_binaries=True)
    db = work / "DBSRV" / "Run"
    tm = work / "TMSRV" / "Run"
    if exe_dir is not None:
        db_src = Path(dbsrv_bin) if dbsrv_bin is not None else exe_dir / "DBSrv"
        shutil.copy(db_src, db / "DBSrv")
        os.chmod(db / "DBSrv", 0o755)
        tm_src = Path(tmsrv_bin) if tmsrv_bin is not None else exe_dir / "TMSrv"
        shutil.copy(tm_src, tm / "TMSrv")
        os.chmod(tm / "TMSrv", 0o755)

    # O teste de jogo solta e pega item no chão: a produção deixa o DropItem em 0.
    config = (tm / "gameconfig.txt").read_bytes()
    config, n = re.subn(rb"\bDropItem([ \t]+)0\b", rb"DropItem\g<1>1", config)
    if n != 1:
        raise SystemExit(f"{tm / 'gameconfig.txt'}: esperava uma linha \"DropItem 0\", achei {n}")
    (tm / "gameconfig.txt").write_bytes(config)

    carry = [base_mob_carry(db, c) for c in (LOGIN_CLASS, LOGIN_CLASS_B)]
    if any(c[CARRY_POTION] != POTION or not c[CARRY_WEAPON] for c in carry) or carry[0][0] == carry[1][0]:
        raise SystemExit(f"BaseMob {BASE_CLASSES[LOGIN_CLASS]}/{BASE_CLASSES[LOGIN_CLASS_B]}: Carry[0..1] "
                         f"{carry[0][:2]}/{carry[1][:2]}, o LoginClient espera armas diferentes e a poção {POTION}")
    return db, tm, ips[0]


def start_xvfb():
    r, w = os.pipe()
    proc = subprocess.Popen(["Xvfb", "-displayfd", str(w), "-screen", "0", "640x480x24", "-nolisten", "tcp"],
                            pass_fds=(w,), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    os.close(w)
    with os.fdopen(r) as f:
        num = f.readline().strip()
    if not num:
        proc.kill()
        raise SystemExit("Xvfb não informou o display")
    return proc, ":" + num


def server_log(directory):
    """Conteúdo do log do servidor (.\\Log\\*.txt), em latin-1."""
    return "".join(f.read_text("latin-1") for f in sorted((directory / "Log").glob("*.txt")))


def port_open(port, host="127.0.0.1"):
    try:
        with socket.create_connection((host, port), timeout=1):
            return True
    except OSError:
        return False


class WineHost:
    """wine 32 bits num prefixo próprio, num Xvfb próprio, para o LoginClient.exe."""

    def __init__(self, work):
        for tool in ("wine", "wineserver", "wineboot", "Xvfb"):
            if not shutil.which(tool):
                raise SystemExit(f"falta {tool} no PATH")
        self.xvfb, display = start_xvfb()
        self.env = dict(os.environ, WINEPREFIX=str(work / "wineprefix"), DISPLAY=display,
                        WINEDLLOVERRIDES="mscoree,mshtml=")
        self.env.pop("WAYLAND_DISPLAY", None)
        quiet = dict(self.env, WINEDEBUG="-all")
        subprocess.run(["wineboot", "-i"], env=quiet, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=300)
        subprocess.run(["wineserver", "-w"], env=quiet, timeout=120)

    def run(self, exe, args, cwd, timeout):
        quiet = dict(self.env, WINEDEBUG="-all")
        return subprocess.run(["wine", str(exe), *args], cwd=cwd, env=quiet, capture_output=True,
                              text=True, errors="replace", timeout=timeout)

    def close(self):
        subprocess.run(["wineserver", "-k"], env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.xvfb.send_signal(signal.SIGTERM)
        self.xvfb.wait(timeout=20)


class LinuxHost:
    """Linux nativo: DBSrv e TMSrv do build CMake. ServerAlert (common/Platform.cpp) escreve
    "[título] texto" no stderr do processo, gravado em <dir>/stderr.log. Um SIGTERM segue o
    caminho de fechar a janela no Windows (grava e encerra). O LoginClient.exe é um programa
    Windows e roda no wine."""

    def __init__(self, work, need_wine, sandbox=None):
        self.wine = WineHost(work) if need_wine else None
        self.sandbox = sandbox
        # W2_METRICS_DIR dos servidores (common/Metrics.h), definido no boot.
        self.metrics_dir = None

    def start(self, name, cwd, extra_env=None, extra_rw=()):
        log = cwd / "stderr.log"
        env = dict(os.environ)
        if self.metrics_dir is not None:
            env["W2_METRICS_DIR"] = str(self.metrics_dir)
        if extra_env:
            env.update(extra_env)
        rw = [cwd, cwd.parent.parent / "Common"] + ([self.metrics_dir] if self.metrics_dir is not None else [])
        rw.extend(extra_rw)
        proc = spawn(self.sandbox, [cwd / name], cwd, env, rw, subprocess.DEVNULL, open(log, "wb"))
        return Server(self, name, proc, log)

    # Alertas que o teste provoca de propósito (a duplicação forçada): não contam como problema, e o
    # teste confere à parte que vieram.
    expected_alerts = []

    def problems(self, server):
        text = server.log.read_bytes().decode("utf-8", "replace") if server.log.exists() else ""
        out = [f'{server.name}: MessageBox "{l}"' for l in text.splitlines()
               if l.startswith("[") and not any(re.search(p, l) for p in self.expected_alerts)]
        code = server.proc.poll()
        if code is not None and code < 0:
            out.append(f"{server.name}: terminou pelo sinal {-code}")
        return out

    # Comandos do menu da janela pelo FIFO de controle (common/EventLoop.h): os que não derrubam o
    # servidor, com o texto que cada um ecoa no stderr. Reboot e Exit encerram e ficam de fora;
    # o encerramento já é conferido pelo SIGTERM.
    CONTROL = {
        "TMSrv": [("readgameconfig", "ReadGameConfig"), ("readguild", "ReadGuild"),
                  ("readguildname", "ReadGuildName"), ("reloadmob", "ReloadMob"), ("saveall", "SaveAll")],
        "DBSrv": [("reloadmobbase", "Reload MobBase")],
    }

    def control(self, servers, timeout=15):
        """Manda os comandos pelo FIFO de cada servidor e espera o eco "controle: <texto> (<id>)".
        Confere também o `help` e a recusa de um comando que não existe."""
        problems = []
        for s in servers:
            fifo = s.log.parent / "control.fifo"
            if not fifo.exists():
                problems.append(f"{s.name}: não criou {fifo.name}")
                continue
            cmds = self.CONTROL.get(s.name, [])
            with open(fifo, "w") as f:
                f.write("help\nnao_existe\n" + "".join(c + "\n" for c, _ in cmds))
            want = ["controle: comandos:", 'controle: comando desconhecido "nao_existe"'] + \
                   [f"controle: {label} (" for _, label in cmds]
            end = time.time() + timeout
            while True:
                text = s.log.read_bytes().decode("utf-8", "replace")
                missing = [w for w in want if w not in text]
                if not missing or time.time() > end:
                    break
                time.sleep(0.5)
            problems += [f"{s.name}: o FIFO de controle não ecoou \"{m}\"" for m in missing]
            if not missing:
                print(f"{s.name}: comandos do menu pelo FIFO de controle: {', '.join(c for c, _ in cmds)}")
        return problems

    def run(self, exe, args, cwd, timeout):
        if Path(exe).suffix.lower() == ".exe":
            return self.wine.run(exe, args, cwd, timeout)
        return subprocess.run([str(exe), *args], cwd=cwd, capture_output=True, text=True,
                              errors="replace", timeout=timeout)

    def stop(self, servers, graceful=False):
        """graceful: SIGTERM, o pedido de encerramento do laço de eventos; os dois servidores gravam
        (guildas, configuração, logs) e saem com código 0."""
        problems = []
        for s in reversed(servers):
            if graceful and s.proc.poll() is None:
                s.proc.send_signal(signal.SIGTERM)
                try:
                    code = s.proc.wait(timeout=30)
                    if code != 0:
                        problems.append(f"{s.name}: saiu com código {code} após SIGTERM")
                except subprocess.TimeoutExpired:
                    problems.append(f"{s.name}: não terminou 30s após SIGTERM")
            if s.proc.poll() is None:
                s.proc.kill()
            s.proc.wait(timeout=20)
        return problems

    def close(self):
        if self.wine:
            self.wine.close()


class Server:
    def __init__(self, host, name, proc, log):
        self.host, self.name, self.proc, self.log = host, name, proc, log

    def problems(self):
        msgs = self.host.problems(self)
        code = self.proc.poll()
        if code is not None:
            msgs.append(f"{self.name}: processo terminou (código {code} / 0x{code & 0xFFFFFFFF:08X})")
        return msgs


def wait_port(port, host, servers, timeout):
    end = time.time() + timeout
    while time.time() < end:
        probs = [p for s in servers for p in s.problems()]
        if probs:
            return probs
        if port_open(port, host):
            return []
        time.sleep(0.5)
    return [f"porta {port} não abriu em {timeout}s"]


def find_pg_bin(given):
    """Diretório com initdb, pg_ctl e psql: o dado, o do pg_config ou o maior /usr/lib/postgresql/N/bin."""
    if given:
        return Path(given)
    if shutil.which("initdb"):
        return Path(shutil.which("initdb")).parent
    try:
        out = subprocess.run(["pg_config", "--bindir"], capture_output=True, text=True, check=True).stdout.strip()
        if (Path(out) / "initdb").exists():
            return Path(out)
    except (OSError, subprocess.CalledProcessError):
        pass
    found = sorted(Path("/usr/lib/postgresql").glob("*/bin/initdb"), key=lambda p: int(p.parent.parent.name))
    if not found:
        raise SystemExit("não achei o initdb do Postgres (--pg-bin)")
    return found[-1].parent


class FakeWebhook:
    """Servidor HTTP local no lugar do webhook do Discord: guarda o JSON de cada POST."""

    def __init__(self):
        posts = self.posts = []

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
                posts.append((self.path, json.loads(body)))
                self.send_response(204)
                self.end_headers()

            def log_message(self, *a):
                pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server.server_address[1]}/api/webhooks/1/teste"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def close(self):
        self.server.shutdown()


def parse_metrics(text):
    """{série com rótulos: valor} do formato de texto do Prometheus (sem as linhas #)."""
    out = {}
    for line in text.splitlines():
        if not line or line.startswith("#"):
            continue
        name, _, value = line.rpartition(" ")
        out[name] = float(value)
    return out


def check_metrics_files(metrics_dir, w2db, dupe, quiet=False):
    """Os arquivos .prom do TMSrv e do DBSrv: formato e os contadores que o teste de jogo move."""
    problems = []
    values = {}
    for name in ("w2_tmsrv", "w2_dbsrv"):
        path = metrics_dir / f"{name}.prom"
        if not path.exists():
            problems.append(f"{name}.prom não foi gravado em W2_METRICS_DIR")
            continue
        text = path.read_text()
        families = re.findall(r"^# TYPE (\S+) (counter|gauge|summary)$", text, re.M)
        if len(families) != len(set(families)):
            problems.append(f"{name}.prom: família repetida")
        for line in text.splitlines():
            if line and not line.startswith("#") and not re.match(
                    r'^[a-z_][a-z0-9_]*(\{[a-z_]+="[^"]*"(,[a-z_]+="[^"]*")*\})? -?[0-9.e+]+$', line):
                problems.append(f"{name}.prom: linha fora do formato: {line!r}")
        values.update(parse_metrics(text))
        age = time.time() - values.get(f"{name}_last_write_timestamp_seconds", 0)
        if age > 60:
            problems.append(f"{name}.prom: gravado há {age:.0f}s (o intervalo é de 15 s)")
    if problems:
        return problems
    want = {
        "w2_tmsrv_packets_total": lambda v: v > 20,
        "w2_tmsrv_ticks_total": lambda v: v > 10,
        "w2_tmsrv_tick_seconds_total": lambda v: v > 0,
        "w2_tmsrv_bug_reports_total": lambda v: v == 1,
        "w2_tmsrv_dbsrv_connected": lambda v: v == 1,
        "w2_dbsrv_tmsrv_connected": lambda v: v == 1,
        "w2_dbsrv_saves_total": lambda v: v > 0,
        "w2_dbsrv_w2db_failures_total": lambda v: v == 0,
        "w2_dbsrv_w2db_pending_total": lambda v: v == 0,
    }
    if w2db:
        want["w2_dbsrv_bug_reports_total"] = lambda v: v == 1
        want['w2_dbsrv_login_failures_total{reason="blocked"}'] = lambda v: v == 1
        want["w2_dbsrv_dupe_suspects_total"] = (lambda v: v == 1) if dupe else (lambda v: v == 0)
    for series, ok in want.items():
        if series not in values or not ok(values[series]):
            problems.append(f"métricas: {series} = {values.get(series)}")
    if not problems and not quiet:
        print(f"métricas em arquivo: {values['w2_tmsrv_packets_total']:.0f} pacotes, "
              f"{values['w2_tmsrv_ticks_total']:.0f} ticks (pico {values['w2_tmsrv_tick_seconds_max'] * 1000:.1f} ms), "
              f"{values['w2_dbsrv_saves_total']:.0f} gravações, 1 /bug")
    return problems


def check_bug_logs(tm_log, db_log):
    """O /bug nos logs (gravados no encerramento)."""
    problems = []
    if f"etc,bug report {BUG_TEXT}" not in tm_log:
        problems.append("TMSrv: o /bug não está no log")
    if f"{LOGIN_CHAR}" not in db_log or BUG_TEXT not in db_log:
        problems.append("DBSrv: o /bug não chegou (log)")
    return problems


def check_w2db_ops(db, dupe, timeout=20):
    """O /bug no banco (e no Discord falso via w2gm, quando ativo), e o /metrics do DBSrv/w2gm."""
    problems = []
    rows = db.sql("SELECT character_name, text, posted_at IS NOT NULL FROM bug_reports")
    if [(r[0], r[1]) for r in rows] != [(LOGIN_CHAR, BUG_TEXT)]:
        return [f"w2db: bug_reports {rows}, esperado o relato de {LOGIN_CHAR}"]
    if db.webhook is not None:
        end = time.time() + timeout
        while not db.webhook.posts and time.time() < end:
            time.sleep(0.2)
        if len(db.webhook.posts) != 1:
            problems.append(f"Discord falso: {len(db.webhook.posts)} post(s), esperado 1")
        else:
            body = db.webhook.posts[0][1]
            content = body.get("content", "")
            if LOGIN_CHAR not in content or "\\@everyone" not in content or body.get("allowed_mentions") != {"parse": []}:
                problems.append(f"Discord falso: post sem o relato escapado ou com menções: {body}")
        gm_m = db.gm_metrics()
        if gm_m.get("w2db_discord_posts_total") != 1:
            problems.append(f"/metrics do w2gm: w2db_discord_posts_total = {gm_m.get('w2db_discord_posts_total')}, esperado 1")
    m = db.metrics()
    want = {
        "w2db_bug_reports_total": 1,
        "w2db_dupe_suspects_total": 1 if dupe else 0,
        "w2db_database_up": 1,
        'w2db_rpc_errors_total{method="SaveAccount"}': 0,
    }
    for series, v in want.items():
        if m.get(series) != v:
            problems.append(f"/metrics do w2db (DBSrv): {series} = {m.get(series)}, esperado {v}")
    if m.get('w2db_rpc_requests_total{method="SaveAccount"}', 0) == 0:
        problems.append("/metrics do w2db (DBSrv): nenhuma gravação contada")
    if not problems:
        saves = m['w2db_rpc_requests_total{method="SaveAccount"}']
        extra = " e no Discord falso via w2gm (escapado, sem menção)" if db.webhook is not None else ""
        print(f"w2db: /bug no banco{extra}; /metrics do DBSrv com {saves:.0f} gravações")
    return problems


class W2Db:
    """Postgres próprio (só Unix socket, sem fsync) inicializado via `w2db migrate`. Opcionalmente
    sobe também o `w2gm serve` para conferir o worker `/bug` do Discord e `/metrics` do w2gm."""

    def __init__(self, work, exe, pg_bin, timeout=60, sandbox=None, w2gm_exe=None):
        self.work, self.exe, self.pg_bin = work, Path(exe), pg_bin
        work.mkdir(parents=True, exist_ok=True)
        self.sock = Path(tempfile.mkdtemp(prefix="w2db_"))
        self.data = work / "pg"
        self.proc = None
        self.webhook = None
        self.gm_metrics_url = None
        quiet = {"stdout": subprocess.DEVNULL, "stderr": subprocess.STDOUT}
        subprocess.run([str(pg_bin / "initdb"), "-D", str(self.data), "-U", "w2", "--auth=trust", "-E", "UTF8",
                        "--locale=C", "--no-sync"], check=True, **quiet)
        opts = f"-c listen_addresses='' -k {self.sock} -c fsync=off -c full_page_writes=off"
        subprocess.run([str(pg_bin / "pg_ctl"), "-D", str(self.data), "-l", str(work / "pg.log"), "-o", opts, "-w",
                        "start"], check=True, **quiet)
        self.url = f"postgres://w2@localhost/postgres?host={self.sock}"
        self.sql("CREATE DATABASE w2db", db="postgres")
        self.url = f"postgres://w2@localhost/w2db?host={self.sock}"

        env = dict(os.environ, DATABASE_URL=self.url, RUST_LOG="warn", NO_COLOR="1")
        r = subprocess.run([str(self.exe), "migrate"], capture_output=True, text=True, env=env)
        if r.returncode != 0:
            raise SystemExit(f"w2db migrate falhou:\n{r.stdout}{r.stderr}")

        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.metrics_addr = f"127.0.0.1:{s.getsockname()[1]}"
        self.metrics_url = f"http://{self.metrics_addr}/metrics"

        if w2gm_exe is not None:
            self.webhook = FakeWebhook()
            hook_file = work / "discord-webhook"
            hook_file.write_text(self.webhook.url + "\n")
            with socket.socket() as s:
                s.bind(("127.0.0.1", 0))
                gm_addr = f"127.0.0.1:{s.getsockname()[1]}"
            self.gm_metrics_url = f"http://{gm_addr}/metrics"
            gm_env = dict(os.environ, DATABASE_URL=self.url, RUST_LOG="info", NO_COLOR="1")
            log = open(work / "w2gm.log", "wb")
            self.proc = spawn(sandbox, [w2gm_exe, "serve", "--listen", gm_addr,
                                        "--public-url", f"http://{gm_addr}",
                                        "--discord-bugs-webhook-file", hook_file,
                                        "--discord-poll-secs", "1"], work, gm_env, [self.sock], log, subprocess.STDOUT)
            end = time.time() + timeout
            while True:
                try:
                    urllib.request.urlopen(f"http://{gm_addr}/healthz", timeout=2).read()
                    break
                except OSError:
                    if self.proc.poll() is not None or time.time() > end:
                        raise SystemExit(f"w2gm não subiu (log em {work / 'w2gm.log'}):\n{self.log()}")
                    time.sleep(0.2)
            print(f"Postgres em {self.data} (migrado via w2db) + w2gm em http://{gm_addr}")
        else:
            print(f"Postgres em {self.data} (migrado via w2db; métricas do DBSrv em {self.metrics_url})")

    def sql(self, query, db="w2db"):
        """Linhas da consulta, cada uma uma tupla de textos."""
        r = subprocess.run([str(self.pg_bin / "psql"), "-h", str(self.sock), "-U", "w2", "-d", db, "-X", "-q", "-tA",
                            "-F", "\t", "-v", "ON_ERROR_STOP=1", "-c", query], capture_output=True, text=True)
        if r.returncode != 0:
            raise RuntimeError(f"psql: {r.stderr.strip()}")
        return [tuple(l.split("\t")) for l in r.stdout.splitlines() if l]

    def log(self):
        try:
            return (self.work / "w2gm.log").read_text(errors="replace")
        except OSError:
            return ""

    def problems(self):
        out = []
        if self.proc is not None and self.proc.poll() is not None:
            out.append(f"w2gm: saiu com código {self.proc.returncode}")
        for line in re.sub(r"\x1b\[[0-9;]*m", "", self.log()).splitlines():
            if " ERROR " in line or "panicked" in line:
                out.append(f"w2gm: {line.strip()}")
        return out

    def metrics(self):
        """{série: valor} do /metrics da camada w2db no DBSrv."""
        text = urllib.request.urlopen(self.metrics_url, timeout=5).read().decode()
        return parse_metrics(text)

    def gm_metrics(self):
        """{série: valor} do /metrics do w2gm (worker /bug do Discord)."""
        text = urllib.request.urlopen(self.gm_metrics_url, timeout=5).read().decode()
        return parse_metrics(text)

    def check(self):
        """`w2db check` no banco do teste."""
        r = subprocess.run([str(self.exe), "check"], capture_output=True, text=True,
                           env=dict(os.environ, DATABASE_URL=self.url, NO_COLOR="1", RUST_LOG="warn"))
        if r.returncode != 0:
            return [f"w2db check: {l}" for l in r.stdout.splitlines() if l.startswith("PROBLEMA")] or \
                [f"w2db check saiu com {r.returncode}: {r.stderr.strip()}"]
        print("w2db check: " + r.stdout.strip().splitlines()[-1])
        return []

    def close(self):
        if self.webhook is not None:
            self.webhook.close()
        if self.proc is not None and self.proc.poll() is None:
            self.proc.send_signal(signal.SIGTERM)
            try:
                self.proc.wait(10)
            except subprocess.TimeoutExpired:
                self.proc.kill()
        subprocess.run([str(self.pg_bin / "pg_ctl"), "-D", str(self.data), "-m", "fast", "-w", "stop"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        shutil.rmtree(self.sock, ignore_errors=True)


def check_w2db(db):
    """Contas, personagens e itens que o jogo gravou no w2db."""
    problems = []
    accounts = {r[0]: r for r in db.sql(
        "SELECT name_key, password_hash LIKE '$argon2id$%', numeric_hash IS NOT NULL, version FROM accounts")}
    for account in (LOGIN_ACCOUNT, LOGIN_ACCOUNT_B):
        row = accounts.get(account.upper())
        if row is None:
            problems.append(f"w2db: a conta {account.upper()} não está no banco")
        elif row[1] != "t":
            problems.append(f"w2db: a senha da conta {account.upper()} não está em argon2id")
    if LOGIN_ACCOUNT.upper() in accounts and accounts[LOGIN_ACCOUNT.upper()][2] != "t":
        problems.append(f"w2db: a senha numérica de {LOGIN_ACCOUNT.upper()} não foi gravada")
    chars = {r[0]: r for r in db.sql(
        "SELECT c.name, a.name_key, c.class, (SELECT count(*) FROM items i WHERE i.character_id = c.id) "
        "FROM characters c JOIN accounts a ON a.id = c.account_id")}
    for name, account, cls in ((LOGIN_CHAR, LOGIN_ACCOUNT, LOGIN_CLASS), (LOGIN_CHAR_B, LOGIN_ACCOUNT_B, LOGIN_CLASS_B)):
        row = chars.get(name)
        if row is None:
            problems.append(f"w2db: o personagem {name} não está no banco")
            continue
        if row[1] != account.upper() or int(row[2]) != cls:
            problems.append(f"w2db: personagem {name} com conta/classe {row[1]}/{row[2]}, esperado {account.upper()}/{cls}")
        if int(row[3]) == 0:
            problems.append(f"w2db: o personagem {name} está sem itens no banco")
    if len(chars) != 2:
        problems.append(f"w2db: esperava 2 personagens (o apagado sai do banco), há {sorted(chars)}")
    orphans = db.sql("SELECT i.serial FROM items i WHERE NOT EXISTS (SELECT 1 FROM item_events e WHERE "
                     "e.serial = i.serial AND e.kind IN ('create', 'import', 'dupe_suspect'))")
    if orphans:
        problems.append(f"w2db: itens sem evento de criação: {[r[0] for r in orphans]}")
    if not problems:
        n = db.sql("SELECT count(*), count(DISTINCT kind) FROM item_events")[0]
        print(f"w2db: 2 contas e 2 personagens no banco, itens com serial ({n[0]} eventos, {n[1]} tipos)")
    return problems


ITEM_HOME = ("SELECT i.serial, a.name_key, (SELECT ca.name_key FROM item_events e JOIN accounts ca ON ca.id = "
             "e.account_id WHERE e.serial = i.serial AND e.kind = 'create'), i.ev1, "
             "(SELECT string_agg(e.kind, ',' ORDER BY e.id) FROM item_events e WHERE e.serial = i.serial) "
             "FROM items i JOIN accounts a ON a.id = i.account_id WHERE i.container <> 0 AND i.item_index = {}")


def trade_weapons(db_dir):
    """A arma de reserva (Carry[0]) do BaseMob da classe de A e da de B."""
    return base_mob_carry(db_dir, LOGIN_CLASS)[CARRY_WEAPON], base_mob_carry(db_dir, LOGIN_CLASS_B)[CARRY_WEAPON]


def check_w2db_trade(db, db_dir):
    """A arma de reserva de cada conta foi na troca de mão dupla para a outra, com o serial que
    nasceu na conta de origem."""
    problems = []
    weapon_a, weapon_b = trade_weapons(db_dir)
    got = {}
    for index, origin in ((weapon_a, LOGIN_ACCOUNT.upper()), (weapon_b, LOGIN_ACCOUNT_B.upper())):
        rows = [r for r in db.sql(ITEM_HOME.format(index)) if r[2] == origin]
        got[index] = rows
        other = LOGIN_ACCOUNT_B.upper() if origin == LOGIN_ACCOUNT.upper() else LOGIN_ACCOUNT.upper()
        if [r[1] for r in rows] != [other]:
            problems.append(f"w2db: a arma {index} criada em {origin} depois da troca está em "
                            f"{[r[1] for r in rows]}, esperado [{other}]; linhas {rows}")
    if not problems:
        hist = "; ".join(f"{i} {r[0]}: {r[4]}" for i, rows in got.items() for r in rows)
        print(f"w2db: troca de mão dupla pelo serial: cada arma está na outra conta ({hist})")
    return problems


def check_w2db_dupe(db, servers, timeout=20):
    """A duplicação forçada: a pilha de poções de A foi para B com o serial dela, e a cópia que
    ficou com A virou suspeita de duplicação (serial novo, evento dupe_suspect com o original),
    com aviso do DBSrv ao operador."""
    end = time.time() + timeout
    dupes = []
    while time.time() < end and not dupes:
        dupes = db.sql("SELECT e.serial, a.name_key, e.item_index, e.detail->>'original_serial' FROM item_events e "
                       "JOIN accounts a ON a.id = e.account_id WHERE e.kind = 'dupe_suspect'")
        time.sleep(0.5)
    problems = []
    homes = {r[0]: r for r in db.sql(ITEM_HOME.format(POTION))}
    if len(dupes) != 1:
        return [f"w2db: esperava uma suspeita de duplicação (a pilha de poções forçada), há {dupes}"]
    serial, account, index, original = dupes[0]
    if account != LOGIN_ACCOUNT.upper() or int(index) != POTION:
        problems.append(f"w2db: suspeita de duplicação em {account} item {index}, esperado "
                        f"{LOGIN_ACCOUNT.upper()} item {POTION}")
    home = homes.get(original)
    if home is None or home[1] != LOGIN_ACCOUNT_B.upper() or home[2] != LOGIN_ACCOUNT.upper():
        problems.append(f"w2db: o serial original {original} da pilha duplicada não está em "
                        f"{LOGIN_ACCOUNT_B.upper()} vindo de {LOGIN_ACCOUNT.upper()}: {home}")
    db_server = next(s for s in servers if s.name == "DBSrv")
    text = db_server.log.read_bytes().decode("utf-8", "replace") if db_server.log.exists() else ""
    if not any(l.startswith("[w2db]") and "dupe suspect" in l for l in text.splitlines()):
        problems.append("DBSrv: não avisou o operador da suspeita de duplicação (alerta [w2db] no stderr)")
    if not problems:
        print(f"w2db: duplicação forçada acusada: a cópia de A ganhou o serial {serial} (original {original}, "
              f"que foi para {LOGIN_ACCOUNT_B.upper()}), e o DBSrv avisou o operador")
    return problems


def check_w2db_sessions(db, timeout=15):
    """As sessões do DBSrv no w2db (docs/GM.md): o DBSrv zerou todas ao subir (ResetSessions),
    marcou cada conta ao entrar e desmarcou ao sair. Depois do LoginClient, nenhuma no jogo."""
    end = time.time() + timeout
    online = None
    while time.time() < end:
        online = db.sql("SELECT name_key FROM accounts WHERE online_since IS NOT NULL")
        if not online:
            break
        time.sleep(0.5)
    if online:
        return [f"w2db: contas ainda marcadas no jogo depois do LoginClient sair: {online}"]
    m = db.metrics()
    resets = m.get('w2db_rpc_requests_total{method="ResetSessions"}', 0)
    sessions = m.get('w2db_rpc_requests_total{method="SetSession"}', 0)
    errors = m.get('w2db_rpc_errors_total{method="SetSession"}', 0)
    # 2 contas, cada uma entra e sai: 4 no mínimo.
    if resets != 1 or sessions < 4 or errors:
        return [f"w2db: ResetSessions {resets} (esperado 1), SetSession {sessions} (esperado >= 4), erros {errors}"]
    print(f"w2db: sessões do DBSrv conferidas (ResetSessions na subida, {sessions:.0f} SetSession, ninguém no jogo)")
    return []


def banned_login(host, work, game_host, client, db, timeout):
    """O bloqueio pelo painel de GM (banned_until) no login real: o LoginClient no modo `banned`
    espera a mensagem de conta bloqueada e a conexão fechada, sem o 0x10A."""
    db.sql(f"UPDATE accounts SET banned_until = now() + interval '1 day', ban_reason = 'smoke' "
           f"WHERE name_key = '{LOGIN_ACCOUNT.upper()}'")
    cwd = work / "login-banned"
    cwd.mkdir()
    try:
        r = host.run(client, [game_host, str(GAME_PORT), LOGIN_ACCOUNT, LOGIN_PASSWORD, "banned"], cwd, timeout)
    except subprocess.TimeoutExpired:
        return [f"LoginClient banned: não terminou em {timeout:.0f}s"]
    for line in r.stdout.splitlines():
        print(f"  {line}")
    if r.returncode != 0:
        return [f"LoginClient banned: {l}" for l in r.stdout.splitlines() if l.startswith("FALHA")] or \
            [f"LoginClient banned: saiu com código {r.returncode}"]
    print("conta bloqueada pelo GM: o login real foi recusado com a mensagem de bloqueio")
    return []


def prepare(work, exe_dir, dbsrv_bin=None, tmsrv_bin=None):
    db_dir, tm_dir, game_host = build_tree(work, exe_dir, dbsrv_bin=dbsrv_bin, tmsrv_bin=tmsrv_bin)
    return db_dir, tm_dir, game_host


def self_test(host, work, exe_dir, timeout, dbsrv_bin=None, tmsrv_bin=None):
    """Confere o próprio detector: sem o SkillData.csv o DBSrv abre uma MessageBox antes de
    escutar em qualquer porta. Se o detector não a vir, o OK do teste principal não vale nada."""
    db_dir, _, _ = prepare(work, exe_dir, dbsrv_bin=dbsrv_bin, tmsrv_bin=tmsrv_bin)
    (work / "Common" / "SkillData.csv").unlink()
    server = host.start("DBSrv", db_dir)
    try:
        end = time.time() + timeout
        seen = []
        while time.time() < end and not seen:
            seen = server.problems()
            time.sleep(0.5)
    finally:
        host.stop([server])
    if any("MessageBox" in p and "SkillData.csv" in p for p in seen):
        print("autoteste: a MessageBox do SkillData.csv ausente foi detectada")
        return []
    return [f"autoteste: esperava a MessageBox do SkillData.csv ausente, veio {seen or 'nada'}"]


def import_accounts(common):
    """Arquivos de CReadFiles::ImportUser, um por conta: conta, senha, nome, SSN1, SSN2 (não
    nulos), e-mail, telefone, endereço e bônus, um por linha."""
    paths = []
    for account in (LOGIN_ACCOUNT, LOGIN_ACCOUNT_B):
        lines = [account, LOGIN_PASSWORD, "Teste", "111", "222", "teste@exemplo.invalid",
                 "5550000", "RuaTeste", "0"]
        path = common / "ImportUser" / account
        path.write_text("".join(l + "\n" for l in lines))
        paths.append(path)
    return paths


def login(host, work, db_dir, game_host, client, import_files, timeout, db=None, dupe=False):
    """Espera o DBSrv importar as contas e roda o LoginClient contra o TMSrv."""
    end = time.time() + timeout
    while any(f.exists() for f in import_files) and time.time() < end:
        time.sleep(0.5)
    for f in import_files:
        if f.exists():
            return [f"DBSrv: não importou a conta de {f} em {timeout:.0f}s"]
        if db is not None:
            if not db.sql(f"SELECT 1 FROM accounts WHERE name_key = '{f.name.upper()}'"):
                return [f"DBSrv: importou a conta {f.name} mas ela não está no w2db"]
            print(f"conta \"{f.name}\" criada pelo ImportUser no w2db")
            continue
        account = db_dir / "account" / f.name[0].upper() / f.name.upper()
        if not account.exists():
            return [f"DBSrv: importou a conta mas não gravou {account}"]
        print(f"conta \"{f.name}\" criada pelo ImportUser ({account.stat().st_size} bytes)")
    cwd = work / "login"
    cwd.mkdir()
    # Os valores esperados do personagem (ExpectedFor no LoginClient): o BaseMob real da classe.
    shutil.copytree(db_dir / "BaseMob", cwd / "BaseMob")
    args = [game_host, str(GAME_PORT), LOGIN_ACCOUNT, LOGIN_PASSWORD, LOGIN_NUMERIC, LOGIN_CHAR, str(LOGIN_CLASS),
            LOGIN_ACCOUNT_B, LOGIN_CHAR_B, str(LOGIN_CLASS_B)] + (["dupe"] if dupe else [])
    try:
        r = host.run(client, args, cwd, timeout)
    except subprocess.TimeoutExpired:
        return [f"LoginClient: não terminou em {timeout:.0f}s"]
    for line in r.stdout.splitlines():
        print(f"  {line}")
    if r.returncode != 0:
        problems = [l for l in r.stdout.splitlines() if l.startswith("FALHA")]
        return [f"LoginClient: {p}" for p in problems] or [f"LoginClient: saiu com código {r.returncode}"]
    return []


def check_bin_csv(common):
    """Confere tools/w2_bin_csv.py contra o servidor: o ItemList.bin (e o ExtraItem.bin) que o
    servidor gravou a partir do itemlist.csv real tem que ser exatamente o que o leitor imitado
    pelo script monta do mesmo csv, e o csv que o script tira do binário tem que voltar igual."""
    raw, _ = w2_bin_csv.read_table(common / "ItemList.bin", w2_bin_csv.ITEM_FMT, w2_bin_csv.MAX_ITEMLIST,
                                   "ItemList.bin")
    w2_bin_csv.apply_extra(raw, common / "ExtraItem.bin")
    effects, _ = w2_bin_csv.read_effect_names(common / "ItemEffect.h")
    mirror = w2_bin_csv.server_read_itemlist((common / "itemlist.csv").read_bytes(), effects)
    problems = []
    for idx, rec in enumerate(raw):
        rec = w2_bin_csv.item_record(rec)
        want = mirror.get(idx)
        if want is None:
            if not w2_bin_csv.is_empty(rec):
                problems.append(f"w2_bin_csv: o servidor gravou o item {idx}, que o leitor imitado não monta")
        elif want != rec:
            diff = [f"{f}: servidor {a!r}, script {b!r}" for f, a, b in zip(w2_bin_csv.ITEM_FIELDS, rec, want) if a != b]
            problems.append(f"w2_bin_csv: item {idx} difere do servidor ({'; '.join(diff)})")
    out = common.parent / "itemlist.from_bin.csv"
    diffs, _ = w2_bin_csv.convert_itemlist(common / "ItemList.bin", out, common / "ExtraItem.bin",
                                           common / "ItemEffect.h", quiet=True)
    problems += [f"w2_bin_csv: {d}" for d in diffs]
    if not problems:
        print(f"w2_bin_csv: o ItemList.bin do servidor confere com o leitor imitado ({len(mirror)} itens)")
    return problems


def check_status_page(common, db_started, timeout=45):
    """A página de status do DBSrv (Common/status/serv<NN>.htm), que ele grava a cada 30 s: uma
    linha por canal (MAX_SERVER), com a lotação do canal 1, onde está o TMSrv, e -1 nos outros."""
    deadline = db_started + timeout
    # Olha ao menos uma vez: com o LoginClient e o w2db, o prazo já pode ter passado aqui.
    while True:
        pages = sorted((common / "status").glob("serv*.htm"))
        if pages or time.time() >= deadline:
            break
        time.sleep(1)
    if not pages:
        return [f"DBSrv: não gravou a página de status em {common / 'status'} em {timeout}s"]
    lines = pages[0].read_text().split("\n")
    if lines[-1] == "":
        lines.pop()
    try:
        counts = [int(l) for l in lines]
    except ValueError:
        return [f"DBSrv: página de status com linha que não é número: {lines!r}"]
    if len(counts) != 10 or counts[0] < 0 or any(c != -1 for c in counts[1:]):
        return [f"DBSrv: página de status inesperada ({pages[0].name}): {counts}"]
    if list((common / "status").glob("*.part")):
        return ["DBSrv: sobrou um .part da página de status"]
    print(f"página de status: {pages[0].name} com o canal 1 no ar e os outros 9 em -1")
    return []


def boot(host, work, exe_dir, args):
    db_dir, tm_dir, game_host = prepare(work, exe_dir, dbsrv_bin=args.dbsrv, tmsrv_bin=args.tmsrv)
    import_files = import_accounts(work / "Common") if args.login_client else None
    servers = []
    graceful = False  # só encerra com WM_QUIT se os dois chegaram ao fim do tempo no ar
    db = None
    host.metrics_dir = work / "metrics"
    host.metrics_dir.mkdir(parents=True, exist_ok=True)
    try:
        db_extra_env = {}
        db_extra_rw = ()
        if args.w2db:
            db = W2Db(work / "w2db", args.w2db, find_pg_bin(args.pg_bin), sandbox=args.sandbox,
                      w2gm_exe=args.w2gm)
            (db_dir / "w2db.txt").write_text(f"{db.url}\n")
            db_extra_env["W2DB_METRICS_ADDR"] = db.metrics_addr
            db_extra_rw = (db.sock,)
        t0 = db_started = time.time()
        servers.append(host.start("DBSrv", db_dir, extra_env=db_extra_env, extra_rw=db_extra_rw))
        problems = wait_port(DB_PORT, "127.0.0.1", servers, args.timeout)
        if problems:
            return problems
        print(f"DBSrv escutando na {DB_PORT} ({time.time() - t0:.1f}s)")
        t0 = time.time()
        servers.append(host.start("TMSrv", tm_dir))
        problems = wait_port(GAME_PORT, game_host, servers, args.timeout)
        if problems:
            return problems
        print(f"TMSrv conectado ao DBSrv e escutando em {game_host}:{GAME_PORT} ({time.time() - t0:.1f}s)")
        for h, port in (("127.0.0.1", DB_PORT), ("127.0.0.1", ADMIN_PORT), (game_host, GAME_PORT)):
            if not port_open(port, h):
                problems.append(f"conexão de teste em {h}:{port} recusada")
        if args.login_client and not problems:
            problems += login(host, work, db_dir, game_host, args.login_client, import_files, args.timeout, db,
                              args.forced_dupe)
            problems += [p for s in servers for p in s.problems()]
            if not problems:
                print("login e jogo de ponta a ponta conferidos")
            if db is not None and not problems:
                problems += check_w2db(db)
                problems += check_w2db_trade(db, db_dir)
                if args.forced_dupe:
                    problems += check_w2db_dupe(db, servers)
                if not problems:
                    problems += check_w2db_sessions(db)
                if not problems:
                    problems += banned_login(host, work, game_host, args.login_client, db, args.timeout)
        if hasattr(host, "control") and not problems:
            problems += host.control(servers)
            problems += [p for s in servers for p in s.problems()]
        if args.login_client and not problems and db is not None:
            problems += check_w2db_ops(db, args.forced_dupe)
        time.sleep(args.settle)
        if not problems:
            problems += check_status_page(work / "Common", db_started)
        if args.login_client and not problems:
            # Gravadas a cada 15 s: espera uma gravação depois do /bug.
            end = time.time() + 20
            while True:
                found = check_metrics_files(host.metrics_dir, db is not None, args.forced_dupe, quiet=True)
                if not found or time.time() > end:
                    break
                time.sleep(1)
            problems += check_metrics_files(host.metrics_dir, db is not None, args.forced_dupe)
        problems += [p for s in servers for p in s.problems()]
        if db is not None:
            problems += db.problems()
            if not problems:
                problems += db.check()
        graceful = not problems
    finally:
        stop_problems = host.stop(servers, graceful=graceful)
        if db is not None:
            stop_problems += db.problems()
            db.close()
    problems += stop_problems
    # O TMSrv só grava "sys,start server" depois de ler o heightmap e o BASE_InitializeBaseDef;
    # sem o heightmap, o Reboot() só registra o erro e volta, e o boot pareceria bom.
    tm_log, db_log = server_log(tm_dir), server_log(db_dir)
    if "sys,start server" not in tm_log:
        problems.append("TMSrv: o log não tem \"sys,start server\" (Reboot não carregou a base)")
    # O DBSrv fecha conexões de IPs fora do serverlist; o TMSrv registraria a queda.
    if "err wsareaddb" in tm_log:
        problems.append("TMSrv: perdeu a conexão com o DBSrv (\"err wsareaddb\")")
    if f"err wsa_accept request from  {game_host}" in db_log:
        problems.append(f"DBSrv: recusou a conexão do TMSrv ({game_host})")
    if not problems and args.login_client:
        problems += check_bug_logs(tm_log, db_log)
    if not problems:
        problems += check_bin_csv(work / "Common")
    if not problems:
        print(f"os dois seguem no ar após {args.settle:.0f}s, sem MessageBox")
    return problems


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser()
    ap.add_argument("exe_dir", help="diretório com DBSrv e TMSrv (build CMake no Linux)")
    ap.add_argument("--dbsrv", help="binário do DBSrv (padrão: <exe_dir>/DBSrv)")
    ap.add_argument("--tmsrv", help="binário do TMSrv (padrão: <exe_dir>/TMSrv)")
    ap.add_argument("--keep", help="diretório de trabalho a manter (padrão: temporário)")
    ap.add_argument("--settle", type=float, default=15, help="segundos com os dois no ar (padrão 15)")
    ap.add_argument("--timeout", type=float, default=90, help="espera máxima por cada porta (padrão 90)")
    ap.add_argument("--no-self-test", action="store_true", help="pula o autoteste do detector de MessageBox")
    ap.add_argument("--login-client", help="LoginClient.exe (padrão: o do diretório dos servidores, se houver)")
    ap.add_argument("--require-login", action="store_true", help="falha se não houver LoginClient.exe")
    ap.add_argument("--w2db", help="binário CLI do w2db (services/w2db): contas no Postgres em vez de ./account")
    ap.add_argument("--w2gm", help="opcional com --w2db: binário do w2gm para testar o worker /bug do Discord")
    ap.add_argument("--pg-bin", help="diretório com initdb, pg_ctl e psql (padrão: procura)")
    ap.add_argument("--forced-dupe", action="store_true",
                    help="com --w2db: força uma duplicação numa troca (TMSrv Rust com --features test-hooks ou C++ com DERUST_TEST_HOOKS) e exige que seja acusada")
    ap.add_argument("--sandbox", choices=("user", "system"),
                    help="roda os servidores e o w2db com o isolamento das unidades de produção (systemd-run)")
    args = ap.parse_args()
    if args.forced_dupe and not args.w2db:
        raise SystemExit("--forced-dupe precisa de --w2db")
    if args.w2db:
        args.w2db = Path(args.w2db).resolve()
        if not args.w2db.is_file():
            raise SystemExit(f"falta {args.w2db}")
    if args.w2gm:
        args.w2gm = Path(args.w2gm).resolve()
        if not args.w2gm.is_file():
            raise SystemExit(f"falta {args.w2gm}")
    elif args.w2db and args.w2db.with_name("w2gm").is_file():
        args.w2gm = args.w2db.with_name("w2gm")
    if args.dbsrv:
        args.dbsrv = Path(args.dbsrv).resolve()
        if not args.dbsrv.is_file():
            raise SystemExit(f"falta {args.dbsrv}")
    if args.tmsrv:
        args.tmsrv = Path(args.tmsrv).resolve()
        if not args.tmsrv.is_file():
            raise SystemExit(f"falta {args.tmsrv}")

    exe_dir = Path(args.exe_dir).resolve()
    required = [e for e, override in (("DBSrv", args.dbsrv), ("TMSrv", args.tmsrv)) if not override]
    for exe in required:
        if not (exe_dir / exe).is_file():
            raise SystemExit(f"falta {exe_dir / exe}")
    if args.login_client:
        client = Path(args.login_client).resolve()
    elif (exe_dir / "LoginClient").exists():
        client = exe_dir / "LoginClient"
    else:
        client = exe_dir / "LoginClient.exe"
    if client.exists():
        args.login_client = client
    elif args.require_login or args.login_client:
        raise SystemExit(f"falta {client} (--require-login)")
    else:
        args.login_client = None
        print(f"sem {client.name}: o login de ponta a ponta não será conferido")
    game_host = local_ips()[0]  # o TMSrv escuta só no IP do LocalIP.txt
    busy = [p for p in (DB_PORT, ADMIN_PORT) if port_open(p)] + [GAME_PORT] * port_open(GAME_PORT, game_host)
    if busy:
        raise SystemExit(f"portas já em uso neste host: {busy}")

    if args.keep:
        work = Path(args.keep).resolve()
        if work.exists():
            shutil.rmtree(work)
        work.mkdir(parents=True)
    else:
        work = Path(tempfile.mkdtemp(prefix="server_boot_"))

    need_wine = bool(args.login_client) and Path(args.login_client).suffix.lower() == ".exe"
    host = LinuxHost(work, need_wine, args.sandbox)
    if args.forced_dupe:
        host.expected_alerts.append(r"^\[w2db\] err,w2db 1 dupe suspect\(s\) in " + LOGIN_ACCOUNT.upper() + ",")
    print("plataforma: Linux nativo" + (" (LoginClient no wine + Xvfb)" if need_wine else "")
          + (f" (servidores isolados pelo systemd, gerenciador {args.sandbox})" if args.sandbox else ""))
    try:
        problems = ([] if args.no_self_test
                    else self_test(host, work / "selftest", exe_dir, args.timeout,
                                   dbsrv_bin=args.dbsrv, tmsrv_bin=args.tmsrv))
        if not problems:
            problems = boot(host, work / "boot", exe_dir, args)
    finally:
        host.close()

    if problems:
        for p in problems:
            print(f"::error::{p}")
        print(f"resultado: FALHA (trabalho em {work})")
        return 1
    if not args.keep:
        shutil.rmtree(work, ignore_errors=True)
    print("resultado: OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
