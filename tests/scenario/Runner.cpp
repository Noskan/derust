/// @file Runner.cpp
/// @brief Executor dos cenários: carrega o mundo uma vez e roda cada cenário num processo filho.
///
/// Uso: scenario_tests <árvore> [filtro...] [-j N] [-v] [--list] [--keep]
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
};

std::vector<Entry>& Registry()
{
	static std::vector<Entry> r;
	return r;
}

int g_failures = 0;
constexpr int kTimeoutSec = 300;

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

Registrar::Registrar(const char* name, const char* file, ScenarioFn fn)
{
	Registry().push_back({ name, file, fn });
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
	bool verbose = false, list = false, keep = false;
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
		std::fprintf(stderr, "uso: %s <árvore> [filtro...] [-j N] [-v] [--list] [--keep]\n", argv[0]);
		return 2;
	}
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
			args.push_back(argv[i]);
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
	std::printf("mundo carregado em %.1f s; %zu cenário(s), %d em paralelo\n", initSec, selected.size(), jobs);
	std::fflush(stdout);

	std::map<pid_t, Running> running;
	size_t next = 0, passed = 0;
	std::vector<std::string> failed;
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
				alarm(kTimeoutSec);
				BeginProfile(e->name);
				sc::BeginScenario(e->name);
				e->fn();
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
		const bool ok = WIFEXITED(status) && WEXITSTATUS(status) == 0;
		std::string why;
		if (WIFSIGNALED(status))
			why = WTERMSIG(status) == SIGALRM ? " (tempo esgotado)" : std::string(" (sinal ") + strsignal(WTERMSIG(status)) + ")";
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

	const double total = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
	std::printf("\n%zu de %zu cenário(s) ok em %.1f s\n", passed, selected.size(), total);
	for (const std::string& f : failed)
		std::printf("  falhou: %s\n", f.c_str());
	fs::current_path(fs::temp_directory_path());
	if (keep)
		std::printf("árvore mantida em %s\n", work.c_str());
	else
		fs::remove_all(work, ec);
	return failed.empty() ? 0 : 1;
}
