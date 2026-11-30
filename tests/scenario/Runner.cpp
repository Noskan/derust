/// @file Runner.cpp
/// @brief Executor dos cenários: carrega o mundo uma vez e roda cada cenário num processo filho.
///
/// Uso: scenario_tests <árvore> [filtro...] [-j N] [-v] [--list] [--keep]
///                      [--sweep [--known ARQ] [--failures ARQ]]
///   <árvore>   a árvore do servidor montada de data/ (tests/CMakeLists.txt, game_tree). Ela é
///              copiada para um diretório temporário, porque o servidor grava nela (logs e os NPCs
///              de imposto). O servidor muda para o diretório do próprio executável
///              (BASE_InitModuleDir, também no CNPCSummon::Initialize), então o executor se copia
///              para TMSRV/Run da cópia e continua de lá (exec), como o tools/fuzz_tmsrv.py faz.
///   filtro     só os cenários cujo nome contém algum dos filtros
///   -j N       cenários em paralelo (padrão: o número de CPUs)
///   -v         mostra a saída de todos os cenários, não só dos que falharam
///   --list     só lista os cenários
///   --keep     não apaga a cópia da árvore (o caminho sai no fim)
///   --sweep    roda as varreduras (SWEEP) em vez dos cenários
///   --known    as falhas conhecidas das varreduras (tests/scenario/known_failures.txt)
///   --failures grava todas as falhas de caso desta rodada no formato do --known (para a triagem)
///
/// Varredura: cada caso que falha sai como `@@caso <id>\t<mensagem>` na saída do filho, e o
/// executor compara com o --known. A varredura falha com caso novo que falhou, com caso conhecido
/// que não falha mais (a lista tem de encolher junto) e com CHECK, REQUIRE ou queda.
///
/// Cada cenário roda num fork do processo com o mundo carregado: o que um cenário muda no mundo
/// não chega aos outros, e uma queda (ASan, UBSan, SIGSEGV) vira a falha daquele cenário.
///
/// Num build com -fprofile-instr-generate e LLVM_PROFILE_FILE definido, cada filho zera os
/// contadores herdados da carga do mundo e grava os seus em scenario-<nome>.profraw, no diretório
/// do LLVM_PROFILE_FILE: a cobertura medida (tools/coverage_map.py) é só a dos cenários.
#include "Scenario.h"

#include <sys/wait.h>
#include <unistd.h>

#include <algorithm>
#include <chrono>
#include <csignal>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <map>
#include <string>
#include <thread>
#include <vector>

namespace fs = std::filesystem;

// O runtime de perfil do LLVM (compiler-rt), presente só nos builds com -fprofile-instr-generate.
extern "C" void __llvm_profile_reset_counters(void) __attribute__((weak));
extern "C" void __llvm_profile_set_filename(const char*) __attribute__((weak));

namespace
{

struct Entry
{
	const char* name;
	const char* file;
	sc::ScenarioFn fn;
	bool sweep;
};

std::vector<Entry>& Registry()
{
	static std::vector<Entry> r;
	return r;
}

int g_failures = 0;
long long g_cases = 0;
constexpr int kTimeoutSec = 300;
constexpr int kSweepTimeoutSec = 3600;

/// As falhas conhecidas: `<varredura>/<caso>  motivo`, uma por linha (# comenta).
bool ReadKnown(const char* path, std::map<std::string, std::string>& known)
{
	FILE* fp = std::fopen(path, "r");
	if (!fp)
	{
		std::fprintf(stderr, "não abri %s\n", path);
		return false;
	}
	char line[2048];
	int no = 0;
	bool ok = true;
	while (std::fgets(line, sizeof(line), fp))
	{
		no++;
		std::string l = line;
		while (!l.empty() && (l.back() == '\n' || l.back() == '\r' || l.back() == ' ' || l.back() == '\t'))
			l.pop_back();
		if (l.empty() || l[0] == '#')
			continue;
		const size_t sp = l.find_first_of(" \t");
		const size_t why = sp == std::string::npos ? std::string::npos : l.find_first_not_of(" \t", sp);
		if (why == std::string::npos || l.find('/') == std::string::npos || l.find('/') > sp)
		{
			std::fprintf(stderr, "%s:%d: falta o motivo, ou o caso não é <varredura>/<id>: %s\n", path, no, l.c_str());
			ok = false;
			continue;
		}
		known[l.substr(0, sp)] = l.substr(why);
	}
	std::fclose(fp);
	return ok;
}

/// O que a varredura relatou: as falhas por caso e quantos casos rodaram.
struct SweepResult
{
	std::map<std::string, std::string> failures;
	long long cases = 0;
	std::string rest;	// a saída sem as linhas @@
};

SweepResult ParseSweep(const char* sweep, FILE* out)
{
	SweepResult r;
	std::rewind(out);
	char line[4096];
	while (std::fgets(line, sizeof(line), out))
	{
		if (std::strncmp(line, "@@caso ", 7) == 0)
		{
			std::string l = line + 7;
			while (!l.empty() && l.back() == '\n')
				l.pop_back();
			const size_t tab = l.find('\t');
			const std::string id = std::string(sweep) + "/" + l.substr(0, tab);
			if (!r.failures.count(id))
				r.failures[id] = tab == std::string::npos ? "" : l.substr(tab + 1);
		}
		else if (std::strncmp(line, "@@casos ", 8) == 0)
			r.cases = std::atoll(line + 8);
		else
			r.rest += line;
	}
	return r;
}

/// No filho, antes do cenário: o perfil passa a ser só o dele (ver o cabeçalho).
void BeginProfile(const char* scenario)
{
	const char* env = std::getenv("LLVM_PROFILE_FILE");
	if (!env || !*env || !__llvm_profile_reset_counters || !__llvm_profile_set_filename)
		return;
	static std::string file;	// o runtime guarda o ponteiro
	file = (fs::path(env).parent_path() / (std::string("scenario-") + scenario + ".profraw")).string();
	__llvm_profile_set_filename(file.c_str());
	__llvm_profile_reset_counters();
}

struct Running
{
	const Entry* entry;
	FILE* out;
	std::chrono::steady_clock::time_point start;
};

}  // namespace

namespace sc
{

Registrar::Registrar(const char* name, const char* file, ScenarioFn fn, bool sweep)
{
	Registry().push_back({ name, file, fn, sweep });
}

void CaseFail(const std::string& id, const char* fmt, ...)
{
	char msg[1024];
	va_list ap;
	va_start(ap, fmt);
	std::vsnprintf(msg, sizeof(msg), fmt, ap);
	va_end(ap);
	for (char* c = msg; *c; c++)
		if (*c == '\n' || *c == '\t')
			*c = ' ';
	std::printf("@@caso %s\t%s\n", id.c_str(), msg);
}

void CaseRan()
{
	++g_cases;
}

void Fail(const char* file, int line, const char* fmt, ...)
{
	std::fprintf(stderr, "FALHA [%s:%d]: ", fs::path(file).filename().c_str(), line);
	va_list ap;
	va_start(ap, fmt);
	std::vfprintf(stderr, fmt, ap);
	va_end(ap);
	std::fputc('\n', stderr);
	std::fflush(stderr);
	++g_failures;
}

void Abort(const char* file, int line, const char* fmt, ...)
{
	std::fprintf(stderr, "FALHA [%s:%d]: ", fs::path(file).filename().c_str(), line);
	va_list ap;
	va_start(ap, fmt);
	std::vfprintf(stderr, fmt, ap);
	va_end(ap);
	std::fputs(" (cenário interrompido)\n", stderr);
	std::fflush(nullptr);
	std::exit(1);
}

void Note(const char* fmt, ...)
{
	va_list ap;
	va_start(ap, fmt);
	std::vprintf(fmt, ap);
	va_end(ap);
	std::putchar('\n');
}

}  // namespace sc

int main(int argc, char** argv)
{
	std::vector<std::string> filters;
	const char* tree = nullptr;
	const char* inTree = nullptr;	// --in-tree <cópia>: já rodando de dentro da cópia
	int jobs = static_cast<int>(std::max(1u, std::thread::hardware_concurrency()));
	bool verbose = false, list = false, keep = false, sweep = false;
	const char* knownPath = nullptr;
	const char* failuresPath = nullptr;
	for (int i = 1; i < argc; i++)
	{
		const std::string a = argv[i];
		if (a == "-j" && i + 1 < argc)
			jobs = std::max(1, std::atoi(argv[++i]));
		else if (a == "-v")
			verbose = true;
		else if (a == "--list")
			list = true;
		else if (a == "--keep")
			keep = true;
		else if (a == "--sweep")
			sweep = true;
		else if (a == "--known" && i + 1 < argc)
			knownPath = argv[++i];
		else if (a == "--failures" && i + 1 < argc)
			failuresPath = argv[++i];
		else if (a == "--in-tree" && i + 1 < argc)
			inTree = argv[++i];
		else if (!tree)
			tree = argv[i];
		else
			filters.push_back(a);
	}

	std::vector<const Entry*> selected;
	for (const Entry& e : Registry())
	{
		if (e.sweep != sweep)
			continue;
		bool ok = filters.empty();
		for (const std::string& f : filters)
			ok = ok || std::string(e.name).find(f) != std::string::npos;
		if (ok)
			selected.push_back(&e);
	}
	std::sort(selected.begin(), selected.end(), [](const Entry* a, const Entry* b) { return std::strcmp(a->name, b->name) < 0; });
	if (list)
	{
		for (const Entry* e : selected)
			std::printf("%s  (%s)\n", e->name, fs::path(e->file).filename().c_str());
		return 0;
	}
	if (!tree)
	{
		std::fprintf(stderr, "uso: %s <árvore> [filtro...] [-j N] [-v] [--list] [--keep] [--sweep [--known ARQ] [--failures ARQ]]\n",
			argv[0]);
		return 2;
	}
	std::map<std::string, std::string> known;
	if (knownPath && !ReadKnown(knownPath, known))
		return 2;
	if (selected.empty())
	{
		std::fprintf(stderr, "nenhum cenário casa com o filtro\n");
		return 2;
	}

	std::error_code ec;
	if (!inTree)
	{
		// A cópia da árvore, o executor dentro dela, e exec.
		const fs::path src = fs::absolute(tree);
		// O perfil relativo cairia dentro da cópia, que é apagada no fim.
		if (const char* prof = std::getenv("LLVM_PROFILE_FILE"); prof && *prof && fs::path(prof).is_relative())
			setenv("LLVM_PROFILE_FILE", fs::absolute(prof).c_str(), 1);
		if (!fs::exists(src / "TMSRV/Run"))
		{
			std::fprintf(stderr, "%s não tem TMSRV/Run (a árvore do tools/global_server_data.py build)\n", tree);
			return 2;
		}
		std::string tmpl = (fs::temp_directory_path() / "w2scenario-XXXXXX").string();
		if (!mkdtemp(tmpl.data()))
		{
			std::perror("mkdtemp");
			return 2;
		}
		const fs::path work = tmpl;
		fs::copy(src, work, fs::copy_options::recursive, ec);
		const fs::path exe = work / "TMSRV/Run/scenario_tests";
		if (!ec)
			fs::copy_file(fs::read_symlink("/proc/self/exe"), exe, ec);
		if (ec)
		{
			std::fprintf(stderr, "cópia da árvore para %s: %s\n", work.c_str(), ec.message().c_str());
			return 2;
		}
		std::vector<std::string> args = { exe.string(), work.string() };
		for (int i = 2; i < argc; i++)
		{
			args.push_back(argv[i]);
			// Os caminhos dos arquivos são do diretório de onde o executor foi chamado.
			if ((std::strcmp(argv[i], "--known") == 0 || std::strcmp(argv[i], "--failures") == 0) && i + 1 < argc)
				args.push_back(fs::absolute(argv[++i]).string());
		}
		args.push_back("--in-tree");
		args.push_back(work.string());
		std::vector<char*> cargs;
		for (std::string& a : args)
			cargs.push_back(a.data());
		cargs.push_back(nullptr);
		fs::current_path(work / "TMSRV/Run");
		std::fflush(nullptr);
		execv(exe.c_str(), cargs.data());
		std::perror("execv");
		return 2;
	}
	const fs::path work = inTree;
	fs::current_path(work / "TMSRV/Run");

	const auto t0 = std::chrono::steady_clock::now();
	sc::InitWorld();
	const double initSec = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
	std::printf("mundo carregado em %.1f s; %zu %s, %d em paralelo\n", initSec, selected.size(), sweep ? "varredura(s)" : "cenário(s)",
		jobs);
	std::fflush(stdout);

	std::map<pid_t, Running> running;
	size_t next = 0, passed = 0;
	std::vector<std::string> failed;
	std::map<std::string, std::string> allCaseFailures;
	while (next < selected.size() || !running.empty())
	{
		while (next < selected.size() && static_cast<int>(running.size()) < jobs)
		{
			const Entry* e = selected[next++];
			FILE* out = std::tmpfile();
			std::fflush(nullptr);
			const pid_t pid = fork();
			if (pid < 0)
			{
				std::perror("fork");
				return 2;
			}
			if (pid == 0)
			{
				dup2(fileno(out), 1);
				dup2(fileno(out), 2);
				setvbuf(stdout, nullptr, _IOLBF, 0);
				alarm(e->sweep ? kSweepTimeoutSec : kTimeoutSec);
				BeginProfile(e->name);
				sc::BeginScenario(e->name);
				e->fn();
				if (e->sweep)
					std::printf("@@casos %lld\n", g_cases);
				std::fflush(nullptr);
				std::exit(g_failures ? 1 : 0);
			}
			running[pid] = { e, out, std::chrono::steady_clock::now() };
		}
		int status = 0;
		const pid_t pid = waitpid(-1, &status, 0);
		if (pid < 0)
			break;
		auto it = running.find(pid);
		if (it == running.end())
			continue;
		const Running r = it->second;
		running.erase(it);
		const double sec = std::chrono::duration<double>(std::chrono::steady_clock::now() - r.start).count();
		bool ok = WIFEXITED(status) && WEXITSTATUS(status) == 0;
		std::string why;
		if (WIFSIGNALED(status))
			why = WTERMSIG(status) == SIGALRM ? " (tempo esgotado)" : std::string(" (sinal ") + strsignal(WTERMSIG(status)) + ")";
		if (r.entry->sweep)
		{
			const SweepResult res = ParseSweep(r.entry->name, r.out);
			const std::string prefix = std::string(r.entry->name) + "/";
			std::vector<std::string> fresh, stale;
			int kept = 0;
			for (const auto& f : res.failures)
			{
				allCaseFailures[f.first] = f.second;
				if (known.count(f.first))
					kept++;
				else
					fresh.push_back(f.first + "  " + f.second);
			}
			for (const auto& k : known)
				if (k.first.compare(0, prefix.size(), prefix) == 0 && !res.failures.count(k.first))
					stale.push_back(k.first);
			ok = ok && fresh.empty() && stale.empty();
			std::printf("%s %s%s  %.2f s  (%lld casos, %zu falha(s), %d conhecida(s))\n", ok ? "ok   " : "FALHA", r.entry->name, why.c_str(),
				sec, res.cases, res.failures.size(), kept);
			for (const std::string& f : fresh)
				std::printf("  nova: %s\n", f.c_str());
			for (const std::string& f : stale)
				std::printf("  resolvida: %s (tire do known_failures.txt)\n", f.c_str());
			if (!ok || verbose)
				std::fwrite(res.rest.data(), 1, res.rest.size(), stdout);
			std::fclose(r.out);
			std::fflush(stdout);
			if (ok)
				passed++;
			else
				failed.push_back(r.entry->name);
			continue;
		}
		std::printf("%s %s%s  %.2f s\n", ok ? "ok   " : "FALHA", r.entry->name, why.c_str(), sec);
		if (!ok || verbose)
		{
			std::rewind(r.out);
			char buf[4096];
			size_t n;
			while ((n = std::fread(buf, 1, sizeof(buf), r.out)) > 0)
				std::fwrite(buf, 1, n, stdout);
		}
		std::fclose(r.out);
		std::fflush(stdout);
		if (ok)
			passed++;
		else
			failed.push_back(r.entry->name);
	}

	if (failuresPath)
	{
		if (FILE* fp = std::fopen(failuresPath, "w"))
		{
			std::fprintf(fp, "# falhas de caso desta rodada (scenario_tests --failures)\n");
			for (const auto& f : allCaseFailures)
				std::fprintf(fp, "%s  %s\n", f.first.c_str(), f.second.c_str());
			std::fclose(fp);
		}
		else
			std::fprintf(stderr, "não gravei %s\n", failuresPath);
	}
	const double total = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
	std::printf("\n%zu de %zu %s ok em %.1f s\n", passed, selected.size(), sweep ? "varredura(s)" : "cenário(s)", total);
	for (const std::string& f : failed)
		std::printf("  falhou: %s\n", f.c_str());
	fs::current_path(fs::temp_directory_path());
	if (keep)
		std::printf("árvore mantida em %s\n", work.c_str());
	else
		fs::remove_all(work, ec);
	return failed.empty() ? 0 : 1;
}
