#include "platform/vfs.h"

#if !defined(_WIN32)

#include <algorithm>
#include <cctype>
#include <cerrno>
#include <cstring>
#include <filesystem>
#include <mutex>
#include <unordered_map>
#include <unordered_set>

#if !defined(_WIN32)
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#endif
#if defined(__EMSCRIPTEN__)
#include <emscripten/emscripten.h>
#endif

namespace fs = std::filesystem;

namespace tm_vfs
{
namespace
{
std::mutex g_vfs_mutex;
std::string g_root = ".";
std::unordered_map<std::string, std::string> g_ci_index;
#if defined(__EMSCRIPTEN__)
std::unordered_map<std::string, std::string> g_remote_manifest;
std::unordered_set<std::string> g_remote_inflight;
std::unordered_set<std::string> g_remote_failed;

void dispatch_async_fetch(const std::string& remote_rel, const std::string& fs_target)
{
	EM_ASM({
		if (typeof Module !== 'undefined' && typeof Module.fetchAssetAsync === 'function') {
			Module.fetchAssetAsync(UTF8ToString($0), UTF8ToString($1));
		}
	}, remote_rel.c_str(), fs_target.c_str());
}
#endif
bool g_indexed = false;

std::string to_lower_ascii(const std::string& s)
{
	std::string out = s;
	for (char& ch : out)
	{
		if (ch >= 'A' && ch <= 'Z')
			ch = static_cast<char>(ch - 'A' + 'a');
	}
	return out;
}

std::string strip_text_flag(const char* mode)
{
	std::string out;
	if (!mode)
		return "rb";
	for (const char* p = mode; *p; ++p)
	{
		if (*p != 't')
			out.push_back(*p);
	}
	return out.empty() ? "rb" : out;
}

void rebuild_index_locked()
{
	g_ci_index.clear();
	g_indexed = true;

	std::error_code ec;
	fs::path root_p(g_root);
	if (!fs::exists(root_p, ec))
		return;

	for (auto it = fs::recursive_directory_iterator(
	         root_p, fs::directory_options::skip_permission_denied, ec);
	     !ec && it != fs::recursive_directory_iterator();
	     it.increment(ec))
	{
		std::error_code rel_ec;
		fs::path rel = fs::relative(it->path(), root_p, rel_ec);
		if (rel_ec)
			continue;
		std::string rel_str = rel.generic_string();
		g_ci_index[to_lower_ascii(rel_str)] = it->path().string();
	}
}

bool is_absolute_path(const char* p)
{
	if (!p || !p[0])
		return false;
	if (p[0] == '/')
		return true;
	if (std::isalpha(static_cast<unsigned char>(p[0])) && p[1] == ':')
		return true;
	return false;
}
} // namespace

void init(const char* root_dir_in)
{
	std::lock_guard<std::mutex> lock(g_vfs_mutex);
	if (root_dir_in && root_dir_in[0] != '\0')
		g_root = root_dir_in;
	else
		g_root = ".";
	while (g_root.size() > 1 && (g_root.back() == '/' || g_root.back() == '\\'))
		g_root.pop_back();
#if defined(__EMSCRIPTEN__)
	g_remote_inflight.clear();
	g_remote_failed.clear();
#endif
	rebuild_index_locked();
}

const std::string& root_dir()
{
	return g_root;
}

std::string normalize_rel(const char* raw_path)
{
	if (!raw_path)
		return {};
	std::string s = raw_path;
	for (char& ch : s)
	{
		if (ch == '\\')
			ch = '/';
	}
	// Strip leading "./"
	while (s.size() >= 2 && s[0] == '.' && s[1] == '/')
		s.erase(0, 2);
	// Collapse duplicate slashes
	std::string clean;
	clean.reserve(s.size());
	bool prev_slash = false;
	for (char ch : s)
	{
		if (ch == '/')
		{
			if (!prev_slash)
				clean.push_back('/');
			prev_slash = true;
		}
		else
		{
			clean.push_back(ch);
			prev_slash = false;
		}
	}
	return clean;
}

std::string resolve_read(const char* raw_path)
{
	if (!raw_path || !raw_path[0])
		return {};
	if (is_absolute_path(raw_path))
		return std::string(raw_path);

	std::string rel = normalize_rel(raw_path);
	std::string key = to_lower_ascii(rel);

	std::unique_lock<std::mutex> lock(g_vfs_mutex);
	if (!g_indexed)
		rebuild_index_locked();

	auto it = g_ci_index.find(key);
	if (it != g_ci_index.end())
		return it->second;

	// Fallback: direct join under root (in case file was written after init).
	std::string direct = g_root + "/" + rel;
	std::error_code ec;
	if (fs::exists(direct, ec))
	{
		g_ci_index[key] = direct;
		return direct;
	}

#if defined(__EMSCRIPTEN__)
	// Never perform deprecated synchronous XHR on the main thread: queue async fetch instead.
	std::string remote_rel;
	std::string fs_target;
	auto mit = g_remote_manifest.find(key);
	if (mit != g_remote_manifest.end() && !g_remote_failed.count(key) && !g_remote_inflight.count(key))
	{
		remote_rel = mit->second;
		fs_target = g_root + "/" + remote_rel;
		g_remote_inflight.insert(key);
	}
	lock.unlock();
	if (!remote_rel.empty())
		dispatch_async_fetch(remote_rel, fs_target);
	return direct;
#endif

	// Fallback: walk components case-insensitively.
	fs::path cur(g_root);
	fs::path rel_p(rel);
	bool matched = true;
	for (const auto& part : rel_p)
	{
		std::string part_s = part.string();
		if (part_s.empty() || part_s == ".")
			continue;
		if (part_s == "..")
		{
			cur = cur.parent_path();
			continue;
		}
		fs::path exact = cur / part;
		if (fs::exists(exact, ec))
		{
			cur = exact;
			continue;
		}
		std::string want = to_lower_ascii(part_s);
		bool found_part = false;
		if (fs::is_directory(cur, ec))
		{
			for (const auto& entry : fs::directory_iterator(cur, ec))
			{
				if (to_lower_ascii(entry.path().filename().string()) == want)
				{
					cur = entry.path();
					found_part = true;
					break;
				}
			}
		}
		if (!found_part)
		{
			matched = false;
			break;
		}
	}
	if (matched && fs::exists(cur, ec))
	{
		std::string res = cur.string();
		g_ci_index[key] = res;
		return res;
	}

	return direct;
}

std::string resolve_write(const char* raw_path)
{
	if (!raw_path || !raw_path[0])
		return {};
	if (is_absolute_path(raw_path))
		return std::string(raw_path);

	std::string rel = normalize_rel(raw_path);
	std::string key = to_lower_ascii(rel);

	std::lock_guard<std::mutex> lock(g_vfs_mutex);
	if (!g_indexed)
		rebuild_index_locked();

	auto it = g_ci_index.find(key);
	if (it != g_ci_index.end())
		return it->second;

	fs::path rel_p(rel);
	fs::path parent = rel_p.parent_path();
	std::string filename = rel_p.filename().string();

	fs::path target_dir(g_root);
	if (!parent.empty())
	{
		std::string parent_key = to_lower_ascii(parent.generic_string());
		auto pit = g_ci_index.find(parent_key);
		if (pit != g_ci_index.end())
			target_dir = pit->second;
		else
			target_dir = fs::path(g_root) / parent;
	}

	std::error_code ec;
	fs::create_directories(target_dir, ec);
	std::string res = (target_dir / filename).string();
	g_ci_index[key] = res;
	return res;
}

bool exists(const char* raw_path)
{
	std::string resolved = resolve_read(raw_path);
	std::error_code ec;
	return !resolved.empty() && fs::exists(resolved, ec) && !fs::is_directory(resolved, ec);
}

bool is_local(const char* raw_path)
{
	if (!raw_path || !raw_path[0])
		return false;
	if (is_absolute_path(raw_path))
	{
		std::error_code ec;
		return fs::exists(raw_path, ec) && !fs::is_directory(raw_path, ec);
	}
	std::string rel = normalize_rel(raw_path);
	std::string key = to_lower_ascii(rel);
	std::lock_guard<std::mutex> lock(g_vfs_mutex);
	if (!g_indexed)
		rebuild_index_locked();
	if (g_ci_index.find(key) != g_ci_index.end())
		return true;
	std::string direct = g_root + "/" + rel;
	std::error_code ec;
	if (fs::exists(direct, ec) && !fs::is_directory(direct, ec))
	{
		g_ci_index[key] = direct;
		return true;
	}
	return false;
}

bool is_failed(const char* raw_path)
{
#if defined(__EMSCRIPTEN__)
	if (!raw_path || !raw_path[0])
		return true;
	std::string key = to_lower_ascii(normalize_rel(raw_path));
	std::lock_guard<std::mutex> lock(g_vfs_mutex);
	if (g_remote_failed.count(key) > 0)
		return true;
	// If neither local nor in the remote manifest, it will never arrive.
	return g_ci_index.find(key) == g_ci_index.end() && g_remote_manifest.find(key) == g_remote_manifest.end();
#else
	(void)raw_path;
	return false;
#endif
}

bool ensure_local_or_fetch_async(const char* raw_path)
{
#if !defined(__EMSCRIPTEN__)
	(void)raw_path;
	return true;
#else
	if (!raw_path || !raw_path[0])
		return false;
	if (is_absolute_path(raw_path))
		return true;
	std::string rel = normalize_rel(raw_path);
	std::string key = to_lower_ascii(rel);
	std::string remote_rel;
	std::string fs_target;
	{
		std::lock_guard<std::mutex> lock(g_vfs_mutex);
		if (!g_indexed)
			rebuild_index_locked();
		if (g_ci_index.find(key) != g_ci_index.end())
			return true;
		std::string direct = g_root + "/" + rel;
		std::error_code ec;
		if (fs::exists(direct, ec) && !fs::is_directory(direct, ec))
		{
			g_ci_index[key] = direct;
			return true;
		}
		if (g_remote_failed.count(key) > 0)
			return false;
		auto mit = g_remote_manifest.find(key);
		if (mit != g_remote_manifest.end() && !g_remote_inflight.count(key))
		{
			remote_rel = mit->second;
			fs_target = g_root + "/" + remote_rel;
			g_remote_inflight.insert(key);
		}
	}
	if (!remote_rel.empty())
		dispatch_async_fetch(remote_rel, fs_target);
	return false;
#endif
}

bool read_all(const char* raw_path, std::vector<uint8_t>& out)
{
	out.clear();
	FILE* fp = fopen_vfs(raw_path, "rb");
	if (!fp)
		return false;
	std::fseek(fp, 0, SEEK_END);
	long sz = std::ftell(fp);
	if (sz < 0)
	{
		std::fclose(fp);
		return false;
	}
	std::fseek(fp, 0, SEEK_SET);
	out.resize(static_cast<size_t>(sz));
	if (sz > 0)
	{
		size_t n = std::fread(out.data(), 1, static_cast<size_t>(sz), fp);
		out.resize(n);
	}
	std::fclose(fp);
	return true;
}

FILE* fopen_vfs(const char* raw_path, const char* mode)
{
	if (!raw_path || !mode)
		return nullptr;
	std::string clean_mode = strip_text_flag(mode);
	bool is_write = (clean_mode.find('w') != std::string::npos ||
	                 clean_mode.find('a') != std::string::npos ||
	                 clean_mode.find('+') != std::string::npos);
	std::string path = is_write ? resolve_write(raw_path) : resolve_read(raw_path);
	return std::fopen(path.c_str(), clean_mode.c_str());
}

int fopen_s_vfs(FILE** out_fp, const char* raw_path, const char* mode)
{
	if (!out_fp)
		return EINVAL;
	*out_fp = fopen_vfs(raw_path, mode);
	return (*out_fp != nullptr) ? 0 : (errno ? errno : ENOENT);
}

int open_vfs(const char* raw_path, int msvc_oflag, int pmode)
{
#if defined(_WIN32)
	(void)raw_path;
	(void)msvc_oflag;
	(void)pmode;
	return -1;
#else
	if (!raw_path)
		return -1;
	// MSVC CRT flags (from <fcntl.h> on Windows):
	// _O_RDONLY = 0x0000, _O_WRONLY = 0x0001, _O_RDWR = 0x0002,
	// _O_APPEND = 0x0008, _O_CREAT  = 0x0100, _O_TRUNC = 0x0200,
	// _O_BINARY = 0x8000 (TMLog.cpp passes 33049 == 0x8119 == WRONLY|APPEND|CREAT|BINARY)
	int acc = msvc_oflag & 0x0003;
	int posix_flags = (acc == 1) ? O_WRONLY : (acc == 2 ? O_RDWR : O_RDONLY);
	if (msvc_oflag & 0x0008)
		posix_flags |= O_APPEND;
	if (msvc_oflag & 0x0100)
		posix_flags |= O_CREAT;
	if (msvc_oflag & 0x0200)
		posix_flags |= O_TRUNC;

	bool is_write = (acc != 0) || ((msvc_oflag & 0x0100) != 0);
	std::string path = is_write ? resolve_write(raw_path) : resolve_read(raw_path);
	mode_t mode = (pmode == 0) ? 0644 : static_cast<mode_t>(pmode | 0600);
	return ::open(path.c_str(), posix_flags, mode);
#endif
}

int32_t filelength_vfs(int fd)
{
#if defined(_WIN32)
	(void)fd;
	return -1;
#else
	struct stat st{};
	if (::fstat(fd, &st) != 0)
		return -1;
	return static_cast<int32_t>(st.st_size);
#endif
}

int read_vfs(int fd, void* dst, unsigned int count)
{
#if defined(_WIN32)
	(void)fd;
	(void)dst;
	(void)count;
	return -1;
#else
	ssize_t n = ::read(fd, dst, count);
	return static_cast<int>(n);
#endif
}

int write_vfs(int fd, const void* src, unsigned int count)
{
#if defined(_WIN32)
	(void)fd;
	(void)src;
	(void)count;
	return -1;
#else
	ssize_t n = ::write(fd, src, count);
	return static_cast<int>(n);
#endif
}

int close_vfs(int fd)
{
#if defined(_WIN32)
	(void)fd;
	return -1;
#else
	return ::close(fd);
#endif
}

int commit_vfs(int fd)
{
#if defined(_WIN32)
	(void)fd;
	return 0;
#else
	return ::fsync(fd);
#endif
}

void persist_file(const char* raw_path)
{
#if defined(__EMSCRIPTEN__)
	if (!raw_path || !raw_path[0])
		return;
	std::string rel = normalize_rel(raw_path);
	std::string full = resolve_read(raw_path);
	if (rel.empty() || full.empty())
		return;
	EM_ASM({
		if (typeof Module !== 'undefined' && typeof Module.persistUserFile === 'function') {
			Module.persistUserFile(UTF8ToString($0), UTF8ToString($1));
		}
	}, rel.c_str(), full.c_str());
#else
	(void)raw_path;
#endif
}

} // namespace tm_vfs

#if defined(__EMSCRIPTEN__)
extern "C" EMSCRIPTEN_KEEPALIVE void tm_vfs_register_manifest_entry(const char* rel_path)
{
	if (!rel_path || !rel_path[0])
		return;
	std::string rel = tm_vfs::normalize_rel(rel_path);
	std::string lower = rel;
	for (char& ch : lower)
	{
		if (ch >= 'A' && ch <= 'Z')
			ch = static_cast<char>(ch - 'A' + 'a');
	}
	std::lock_guard<std::mutex> lock(tm_vfs::g_vfs_mutex);
	tm_vfs::g_remote_manifest[lower] = std::move(rel);
}

extern "C" EMSCRIPTEN_KEEPALIVE void tm_vfs_mark_local(const char* rel_path, const char* fs_path)
{
	if (!rel_path || !rel_path[0] || !fs_path || !fs_path[0])
		return;
	std::string rel = tm_vfs::normalize_rel(rel_path);
	std::string lower = rel;
	for (char& ch : lower)
	{
		if (ch >= 'A' && ch <= 'Z')
			ch = static_cast<char>(ch - 'A' + 'a');
	}
	std::lock_guard<std::mutex> lock(tm_vfs::g_vfs_mutex);
	tm_vfs::g_remote_inflight.erase(lower);
	tm_vfs::g_remote_failed.erase(lower);
	tm_vfs::g_ci_index[lower] = fs_path;
}

extern "C" EMSCRIPTEN_KEEPALIVE void tm_vfs_mark_failed(const char* rel_path)
{
	if (!rel_path || !rel_path[0])
		return;
	std::string rel = tm_vfs::normalize_rel(rel_path);
	std::string lower = rel;
	for (char& ch : lower)
	{
		if (ch >= 'A' && ch <= 'Z')
			ch = static_cast<char>(ch - 'A' + 'a');
	}
	std::lock_guard<std::mutex> lock(tm_vfs::g_vfs_mutex);
	tm_vfs::g_remote_inflight.erase(lower);
	tm_vfs::g_remote_failed.insert(std::move(lower));
}
#endif

#endif // !defined(_WIN32)
