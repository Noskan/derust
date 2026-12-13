#include "platform/net_transport.h"

#if defined(__EMSCRIPTEN__)

#include <emscripten/emscripten.h>
#include <emscripten/websocket.h>

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <memory>
#include <string>
#include <unordered_map>
#include <vector>

namespace tm_net
{
namespace
{
struct WsConn
{
	uint32_t handle = 0;
	EMSCRIPTEN_WEBSOCKET_T ws = 0;
	bool opened = false;
	bool closed = false;
	std::vector<uint8_t> pending_tx;
	std::vector<uint8_t> rx_buf;
};

std::unordered_map<uint32_t, std::unique_ptr<WsConn>> g_conns;
uint32_t g_next_handle = 1;
std::string g_override_host;
int g_override_port = 0;
std::string g_ws_url;

EM_BOOL on_ws_open(int, const EmscriptenWebSocketOpenEvent*, void* userData)
{
	auto* c = static_cast<WsConn*>(userData);
	if (!c) return EM_TRUE;
	c->opened = true;
	std::fprintf(stderr, "[tm_net/ws] open handle=%u (flushing %zu pending bytes)\n",
	             c->handle, c->pending_tx.size());
	if (!c->pending_tx.empty())
	{
		emscripten_websocket_send_binary(c->ws, c->pending_tx.data(), static_cast<uint32_t>(c->pending_tx.size()));
		c->pending_tx.clear();
	}
	return EM_TRUE;
}

EM_BOOL on_ws_message(int, const EmscriptenWebSocketMessageEvent* ev, void* userData)
{
	auto* c = static_cast<WsConn*>(userData);
	if (!c || !ev || !ev->data || ev->numBytes == 0)
		return EM_TRUE;
	c->rx_buf.insert(c->rx_buf.end(), ev->data, ev->data + ev->numBytes);
	return EM_TRUE;
}

EM_BOOL on_ws_error(int, const EmscriptenWebSocketErrorEvent*, void* userData)
{
	auto* c = static_cast<WsConn*>(userData);
	if (c)
	{
		std::fprintf(stderr, "[tm_net/ws] error handle=%u\n", c->handle);
		c->closed = true;
	}
	return EM_TRUE;
}

EM_BOOL on_ws_close(int, const EmscriptenWebSocketCloseEvent* ev, void* userData)
{
	auto* c = static_cast<WsConn*>(userData);
	if (c)
	{
		std::fprintf(stderr, "[tm_net/ws] close handle=%u code=%u\n", c->handle, ev ? ev->code : 0u);
		c->closed = true;
	}
	return EM_TRUE;
}

std::string build_default_ws_url()
{
	if (!g_ws_url.empty())
		return g_ws_url;
	// Default: connect back to same host on port 8282 (or same origin /ws)
	char buf[256]{};
	EM_ASM({
		var proto = (window.location.protocol === 'https:') ? 'wss://' : 'ws://';
		var url = (typeof Module !== 'undefined' && Module.wsUrl) ? Module.wsUrl : (proto + window.location.host + '/ws');
		stringToUTF8(url, $0, $1);
	}, buf, static_cast<int>(sizeof(buf)));
	return std::string(buf);
}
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
	if (out_host) *out_host = g_override_host.c_str();
	if (out_port) *out_port = g_override_port;
	return true;
}

void set_ws_url(const char* url)
{
	g_ws_url = url ? url : "";
}

uint32_t connect_tcp(const char* host, int port)
{
	const char* target_host = g_override_host.empty() ? (host ? host : "127.0.0.1") : g_override_host.c_str();
	int target_port = (g_override_port > 0) ? g_override_port : port;
	std::string url = build_default_ws_url();
	if (url.find('?') == std::string::npos && target_host[0] && target_port > 0)
	{
		url += "?host=" + std::string(target_host) + "&port=" + std::to_string(target_port);
	}

	EmscriptenWebSocketCreateAttributes attr;
	emscripten_websocket_init_create_attributes(&attr);
	attr.url = url.c_str();
	attr.protocols = nullptr;
	attr.createOnMainThread = EM_TRUE;

	EMSCRIPTEN_WEBSOCKET_T ws = emscripten_websocket_new(&attr);
	if (ws <= 0)
	{
		std::fprintf(stderr, "[tm_net/ws] failed to create websocket %s\n", url.c_str());
		return 0;
	}

	auto conn = std::make_unique<WsConn>();
	uint32_t handle = g_next_handle++;
	if (handle == 0) handle = g_next_handle++;
	conn->handle = handle;
	conn->ws = ws;

	WsConn* raw = conn.get();
	emscripten_websocket_set_onopen_callback(ws, raw, on_ws_open);
	emscripten_websocket_set_onmessage_callback(ws, raw, on_ws_message);
	emscripten_websocket_set_onerror_callback(ws, raw, on_ws_error);
	emscripten_websocket_set_onclose_callback(ws, raw, on_ws_close);

	g_conns.emplace(handle, std::move(conn));
	std::fprintf(stderr, "[tm_net/ws] connecting to %s (handle=%u)\n", url.c_str(), handle);
	return handle;
}

void close_socket(uint32_t handle)
{
	auto it = g_conns.find(handle);
	if (it == g_conns.end())
		return;
	if (it->second->ws > 0)
	{
		emscripten_websocket_set_onopen_callback(it->second->ws, nullptr, nullptr);
		emscripten_websocket_set_onmessage_callback(it->second->ws, nullptr, nullptr);
		emscripten_websocket_set_onerror_callback(it->second->ws, nullptr, nullptr);
		emscripten_websocket_set_onclose_callback(it->second->ws, nullptr, nullptr);
		emscripten_websocket_close(it->second->ws, 1000, "client close");
		emscripten_websocket_delete(it->second->ws);
	}
	g_conns.erase(it);
}

int send_bytes(uint32_t handle, const char* data, int len)
{
	auto it = g_conns.find(handle);
	if (it == g_conns.end() || !data || len <= 0)
		return -1;
	WsConn* c = it->second.get();
	if (c->closed)
		return -1;
	if (!c->opened)
	{
		c->pending_tx.insert(c->pending_tx.end(),
		                     reinterpret_cast<const uint8_t*>(data),
		                     reinterpret_cast<const uint8_t*>(data) + len);
		return len;
	}
	EMSCRIPTEN_RESULT r = emscripten_websocket_send_binary(c->ws, const_cast<char*>(data), static_cast<uint32_t>(len));
	return (r == EMSCRIPTEN_RESULT_SUCCESS) ? len : -1;
}

int recv_bytes(uint32_t handle, char* dst, int max_len)
{
	auto it = g_conns.find(handle);
	if (it == g_conns.end() || !dst || max_len <= 0)
		return -1;
	WsConn* c = it->second.get();
	if (c->rx_buf.empty())
		return c->closed ? -1 : 0;
	size_t n = std::min(c->rx_buf.size(), static_cast<size_t>(max_len));
	std::memcpy(dst, c->rx_buf.data(), n);
	c->rx_buf.erase(c->rx_buf.begin(), c->rx_buf.begin() + static_cast<ptrdiff_t>(n));
	return static_cast<int>(n);
}

int poll_state(uint32_t handle)
{
	auto it = g_conns.find(handle);
	if (it == g_conns.end())
		return 0;
	WsConn* c = it->second.get();
	int mask = 0;
	if (!c->rx_buf.empty())
		mask |= 1;
	if (c->closed && c->rx_buf.empty())
		mask |= 2;
	return mask;
}

int wait_state(uint32_t handle, int)
{
	return poll_state(handle);
}
} // namespace tm_net

#elif !defined(_WIN32)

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

void set_ws_url(const char*) {}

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
		return -1;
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

int wait_state(uint32_t handle, int timeout_ms)
{
	auto it = g_fds.find(handle);
	if (it == g_fds.end())
		return 0;
	struct pollfd pfd{};
	pfd.fd = it->second;
	pfd.events = POLLIN;
	int r = ::poll(&pfd, 1, timeout_ms);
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

#endif
