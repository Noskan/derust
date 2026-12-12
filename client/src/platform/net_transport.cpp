#include "platform/net_transport.h"

#if !defined(_WIN32)

#include <arpa/inet.h>
#include <cerrno>
#include <cstdio>
#include <cstring>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <string>
#include <sys/socket.h>
#include <unistd.h>
#include <unordered_map>

namespace tm_net
{
namespace
{
std::unordered_map<uint32_t, int> g_fds;
uint32_t g_next_handle = 1;
std::string g_override_host;
int g_override_port = 0;
} // namespace

void set_connect_override(const char* host, int port)
{
	if (host && host[0] && port > 0)
	{
		g_override_host = host;
		g_override_port = port;
	}
}

bool get_connect_override(const char** out_host, int* out_port)
{
	if (g_override_host.empty() || g_override_port <= 0)
		return false;
	if (out_host)
		*out_host = g_override_host.c_str();
	if (out_port)
		*out_port = g_override_port;
	return true;
}

uint32_t connect_tcp(const char* host, int port)
{
	const char* target_host = host;
	int target_port = port;
	if (!g_override_host.empty() && g_override_port > 0)
	{
		target_host = g_override_host.c_str();
		target_port = g_override_port;
	}
	if (!target_host || !target_host[0] || target_port <= 0)
		return 0;

	struct addrinfo hints{};
	hints.ai_family = AF_INET;
	hints.ai_socktype = SOCK_STREAM;
	char port_str[16]{};
	std::snprintf(port_str, sizeof(port_str), "%d", target_port);

	struct addrinfo* res = nullptr;
	if (::getaddrinfo(target_host, port_str, &hints, &res) != 0 || !res)
	{
		std::fprintf(stderr, "[tm_net] getaddrinfo failed for %s:%d\n", target_host, target_port);
		return 0;
	}

	int fd = ::socket(res->ai_family, res->ai_socktype, res->ai_protocol);
	if (fd < 0)
	{
		::freeaddrinfo(res);
		return 0;
	}

	int one = 1;
	::setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));

	// Blocking connect with short timeout (3s) so ConnectServer matches Win32 synchronous semantics
	struct timeval tv{};
	tv.tv_sec = 3;
	tv.tv_usec = 0;
	::setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
	::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));

	if (::connect(fd, res->ai_addr, res->ai_addrlen) < 0)
	{
		std::fprintf(stderr, "[tm_net] connect(%s:%d) failed: %s\n", target_host, target_port, std::strerror(errno));
		::close(fd);
		::freeaddrinfo(res);
		return 0;
	}
	::freeaddrinfo(res);

	// Switch to non-blocking for game loop polling
	int flags = ::fcntl(fd, F_GETFL, 0);
	if (flags >= 0)
		::fcntl(fd, F_SETFL, flags | O_NONBLOCK);

	uint32_t handle = g_next_handle++;
	if (handle == 0)
		handle = g_next_handle++;
	g_fds[handle] = fd;
	std::fprintf(stderr, "[tm_net] connected to %s:%d (handle=%u)\n", target_host, target_port, handle);
	return handle;
}

void close_socket(uint32_t handle)
{
	auto it = g_fds.find(handle);
	if (it == g_fds.end())
		return;
	::close(it->second);
	g_fds.erase(it);
}

int send_bytes(uint32_t handle, const char* data, int len)
{
	auto it = g_fds.find(handle);
	if (it == g_fds.end() || !data || len <= 0)
		return -1;
	ssize_t n = ::send(it->second, data, static_cast<size_t>(len), MSG_NOSIGNAL);
	if (n < 0)
	{
		if (errno == EAGAIN || errno == EWOULDBLOCK)
			return 0;
		return -1;
	}
	return static_cast<int>(n);
}

int recv_bytes(uint32_t handle, char* dst, int max_len)
{
	auto it = g_fds.find(handle);
	if (it == g_fds.end() || !dst || max_len <= 0)
		return -1;
	ssize_t n = ::recv(it->second, dst, static_cast<size_t>(max_len), 0);
	if (n < 0)
	{
		if (errno == EAGAIN || errno == EWOULDBLOCK)
			return 0;
		return -1;
	}
	if (n == 0)
		return -1; // remote closed
	return static_cast<int>(n);
}

int poll_state(uint32_t handle)
{
	auto it = g_fds.find(handle);
	if (it == g_fds.end())
		return 0;
	struct pollfd pfd{};
	pfd.fd = it->second;
	pfd.events = POLLIN;
	int r = ::poll(&pfd, 1, 0);
	if (r <= 0)
		return 0;
	int mask = 0;
	if (pfd.revents & POLLIN)
		mask |= 1;
	if (pfd.revents & (POLLERR | POLLHUP | POLLNVAL))
		mask |= 2;
	return mask;
}
} // namespace tm_net

#endif // !defined(_WIN32)
