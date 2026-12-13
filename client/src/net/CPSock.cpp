#include "core/pch.h"
#include "net/CPSock.h"
#include "net/tmclient_ffi.h"
#if defined(_WIN32)
#include <WinSock2.h>
#include <malloc.h>
#else
#include "platform/net_transport.h"
#endif
#include "common/Basedef.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"

int ConnectPort = 0;

CPSock::CPSock()
{
	Sock = 0;
	Init = 0;
	pSendBuffer = static_cast<char*>(malloc(SEND_BUFFER_SIZE));
	pRecvBuffer = static_cast<char*>(malloc(RECV_BUFFER_SIZE));
	pMsgBuffer = static_cast<char*>(_aligned_malloc(RECV_BUFFER_SIZE, 8));

	if (pSendBuffer)
		memset(pSendBuffer, 0, SEND_BUFFER_SIZE);
	if (pRecvBuffer)
		memset(pRecvBuffer, 0, RECV_BUFFER_SIZE);
	if (pMsgBuffer)
		memset(pMsgBuffer, 0, RECV_BUFFER_SIZE);

	nSendPosition = 0;
	nSentPosition = 0;
	nRecvPosition = 0;
	nProcPosition = 0;
	memset(SendQueue, 0, MAX_KEYWORD_QUEUE);
	memset(RecvQueue, 0, MAX_KEYWORD_QUEUE);
	SendCount = 0;
	RecvCount = 0;
	ErrCount = 0;
}

CPSock::~CPSock()
{
	if (pSendBuffer)
	{
		free(pSendBuffer);
		pSendBuffer = nullptr;
	}
	if (pRecvBuffer)
	{
		free(pRecvBuffer);
		pRecvBuffer = nullptr;
	}
	if (pMsgBuffer)
	{
		_aligned_free(pMsgBuffer);
		pMsgBuffer = nullptr;
	}
}

bool CPSock::WSAInitialize()
{
#if defined(_WIN32)
	WSAData WSAData{};
	return WSAStartup(MAKEWORD(2, 2), &WSAData) == 0;
#else
	return true;
#endif
}

unsigned int CPSock::StartListen(HWND hWnd, int ip, int port, int WSA)
{
#if !defined(_WIN32)
	(void)hWnd; (void)ip; (void)port; (void)WSA;
	return 0;
#else
	sockaddr_in local_sin{};
	char Temp[256]{};

	SOCKET tSock = socket(AF_INET, SOCK_STREAM, 0);
	if (tSock == INVALID_SOCKET)
	{
		MessageBoxA(hWnd, "Initialize socket fail", "ERROR", 0);
		return 0;
	}

	gethostname(Temp, sizeof(Temp));
	local_sin.sin_family = AF_INET;
	local_sin.sin_addr.S_un.S_addr = ip;
	local_sin.sin_port = htons(static_cast<u_short>(port));

	if (bind(tSock, reinterpret_cast<const struct sockaddr*>(&local_sin), sizeof(local_sin)) == SOCKET_ERROR)
	{
		MessageBoxA(hWnd, "Binding fail", "ERROR", 0);
		closesocket(tSock);
		return 0;
	}
	if (listen(tSock, 8) < 0)
	{
		MessageBoxA(hWnd, "Listen fail", "ERROR", 0);
		closesocket(tSock);
		return 0;
	}
	if (WSAAsyncSelect(tSock, hWnd, WSA, FD_ACCEPT) > 0)
	{
		MessageBoxA(hWnd, "WSAAsyncSelect fail", "ERROR", 0);
		closesocket(tSock);
		return 0;
	}

	Sock = static_cast<unsigned int>(tSock);
	return Sock;
#endif
}

namespace
{
#if defined(_WIN32)
bool BindClientSocketWithFallback(SOCKET tSock, int ip)
{
	sockaddr_in local_sin{};
	local_sin.sin_family = AF_INET;
	local_sin.sin_addr.S_un.S_addr = ip;
	local_sin.sin_port = 0;

	if (bind(tSock, reinterpret_cast<const struct sockaddr*>(&local_sin), sizeof(local_sin)) != SOCKET_ERROR)
		return true;

	for (int retry = 0; retry < 2; ++retry)
	{
		ConnectPort += 10;
		local_sin.sin_port = htons(static_cast<u_short>(ConnectPort + 5000));
		if (bind(tSock, reinterpret_cast<const struct sockaddr*>(&local_sin), sizeof(local_sin)) != SOCKET_ERROR)
			return true;
	}
	return false;
}
#endif
} // namespace

unsigned int CPSock::ConnectServer(char* HostAddr, int Port, int ip, int WSA)
{
	nSendPosition = 0;
	nSentPosition = 0;
	nRecvPosition = 0;
	nProcPosition = 0;

	if (Sock)
		CloseSocket();

#if !defined(_WIN32)
	(void)ip;
	(void)WSA;
	uint32_t handle = tm_net::connect_tcp(HostAddr, Port);
	if (handle == 0)
	{
		Sock = 0;
		return 0;
	}
	Sock = handle;
	unsigned int InitCode = INIT_CODE;
	tm_net::send_bytes(handle, reinterpret_cast<const char*>(&InitCode), 4);
	Init = 1;
	return Sock;
#else
	SOCKET tSock = socket(AF_INET, SOCK_STREAM, 0);
	if (tSock == INVALID_SOCKET)
	{
		MessageBoxA(0, "Initialize socket fai", "ERROR", 0);
		return 0;
	}

	if (!BindClientSocketWithFallback(tSock, ip))
	{
		MessageBoxA(0, "Binding fail", "ERROR", 0);
		closesocket(tSock);
		return 0;
	}

	sockaddr_in InAddr{};
	InAddr.sin_addr.S_un.S_addr = inet_addr(HostAddr);
	InAddr.sin_family = AF_INET;
	InAddr.sin_port = htons(static_cast<u_short>(Port));

	if (connect(tSock, reinterpret_cast<const struct sockaddr*>(&InAddr), sizeof(InAddr)) < 0)
	{
		WSAGetLastError();
		closesocket(tSock);
		Sock = 0;
		return 0;
	}

	if (WSAAsyncSelect(tSock, hWndMain, WSA, FD_READ | FD_CLOSE) > 0)
	{
		closesocket(tSock);
		Sock = 0;
		return 0;
	}

	Sock = static_cast<unsigned int>(tSock);
	unsigned int InitCode = INIT_CODE;
	send(tSock, reinterpret_cast<const char*>(&InitCode), 4, 0);
	Init = 1;
	return Sock;
#endif
}

unsigned int CPSock::SingleConnect(char* HostAddr, int Port, int ip, int WSA)
{
	if (Sock)
	{
		CloseSocket();
	}

#if !defined(_WIN32)
	(void)ip;
	(void)WSA;
	uint32_t handle = tm_net::connect_tcp(HostAddr, Port);
	if (handle == 0)
	{
		Sock = 0;
		return 0;
	}
	Sock = handle;
	unsigned int InitCode = INIT_CODE;
	tm_net::send_bytes(handle, reinterpret_cast<const char*>(&InitCode), 4);
	Init = 1;
	return Sock;
#else
	SOCKET tSock = socket(AF_INET, SOCK_STREAM, 0);
	if (tSock == INVALID_SOCKET)
	{
		MessageBoxA(0, "Initialize single socket fai", "ERROR", 0);
		return 0;
	}

	if (!BindClientSocketWithFallback(tSock, ip))
	{
		MessageBoxA(0, "single Binding fail", "ERROR", 0);
		closesocket(tSock);
		return 0;
	}

	sockaddr_in InAddr{};
	InAddr.sin_addr.S_un.S_addr = inet_addr(HostAddr);
	InAddr.sin_family = AF_INET;
	InAddr.sin_port = htons(static_cast<u_short>(Port));

	if (connect(tSock, reinterpret_cast<const struct sockaddr*>(&InAddr), sizeof(InAddr)) < 0)
	{
		WSAGetLastError();
		closesocket(tSock);
		Sock = 0;
		return 0;
	}

	if (WSAAsyncSelect(tSock, hWndMain, WSA, FD_READ | FD_CLOSE) > 0)
	{
		closesocket(tSock);
		Sock = 0;
		return 0;
	}

	Sock = static_cast<unsigned int>(tSock);
	unsigned int InitCode = INIT_CODE;
	send(tSock, reinterpret_cast<const char*>(&InitCode), 4, 0);
	Init = 1;
	return Sock;
#endif
}

int CPSock::Receive()
{
	if (!pRecvBuffer)
		return 0;
	int Rest = RECV_BUFFER_SIZE - nRecvPosition;
	if (Rest <= 0)
		return -1;
#if !defined(_WIN32)
	int tReceiveSize = tm_net::recv_bytes(Sock, &pRecvBuffer[nRecvPosition], Rest);
	if (tReceiveSize < 0)
		return 0;
	if (tReceiveSize == 0)
		return 1; // non-blocking would-block
	if (tReceiveSize == Rest)
		return -1;
	nRecvPosition += tReceiveSize;
	return 1;
#else
	int tReceiveSize = recv(Sock, &pRecvBuffer[nRecvPosition], Rest, 0);
	if (tReceiveSize == SOCKET_ERROR)
		return 0;
	if (tReceiveSize == Rest)
		return -1;

	nRecvPosition += tReceiveSize;
	return 1;
#endif
}

char* CPSock::ReadMessage(int* ErrorCode, int* ErrorType)
{
	if (!pRecvBuffer || !pMsgBuffer)
	{
		if (ErrorCode)
			*ErrorCode = 0;
		return nullptr;
	}

	int32_t len = tmclient_read_message(
		reinterpret_cast<const uint8_t*>(pRecvBuffer),
		reinterpret_cast<int32_t*>(&nRecvPosition),
		reinterpret_cast<int32_t*>(&nProcPosition),
		reinterpret_cast<int32_t*>(&Init),
		reinterpret_cast<const uint8_t*>(RecvQueue),
		reinterpret_cast<int32_t*>(&RecvCount),
		reinterpret_cast<const uint8_t*>(EncodeByte),
		reinterpret_cast<uint8_t*>(pMsgBuffer),
		reinterpret_cast<int32_t*>(ErrorCode),
		reinterpret_cast<int32_t*>(ErrorType));

	return len > 0 ? pMsgBuffer : nullptr;
}

int CPSock::CloseSocket()
{
	nSendPosition = 0;
	nSentPosition = 0;
	nRecvPosition = 0;
	nProcPosition = 0;
	Init = 0;
	if (Sock)
	{
#if defined(_WIN32)
		closesocket(Sock);
#else
		tm_net::close_socket(Sock);
#endif
	}
	Sock = 0;
	return 1;
}

int CPSock::AddMessage(char* pMsg, int Size)
{
	int32_t qKey = tmclient_next_send_keyword(
		reinterpret_cast<const uint8_t*>(SendQueue),
		reinterpret_cast<int32_t*>(&SendCount));

	// When SendQueue yields an explicit byte (including 0 when SendQueue[i] == 0xFF),
	// pass negative sentinel (-256) for 0 so AddMessage(..., FixedKeyWord) does not call rand().
	int fixedKeyWord = 0;
	if (qKey == 0)
		fixedKeyWord = -256;
	else if (qKey > 0)
		fixedKeyWord = qKey;

	return AddMessage(pMsg, Size, fixedKeyWord);
}

int CPSock::AddMessage(char* pMsg, int Size, int FixedKeyWord)
{
	if (!Sock)
	{
		ErrCount = 10;
		return 0;
	}
	if (!pMsg || !pSendBuffer)
	{
		ErrCount = 1;
		return 0;
	}

	uint8_t keyword = FixedKeyWord ? static_cast<uint8_t>(FixedKeyWord) : static_cast<uint8_t>(rand() % 256);
	int32_t ok = tmclient_encrypt_into_send_buf(
		reinterpret_cast<uint8_t*>(pMsg),
		static_cast<int32_t>(Size),
		keyword,
		static_cast<uint32_t>(CurrentTime),
		reinterpret_cast<uint8_t*>(pSendBuffer),
		reinterpret_cast<int32_t*>(&nSendPosition));

	if (!ok)
	{
		ErrCount = 1;
		return 0;
	}

	LastSendTime = CurrentTime;
	SendMessageA();
	return 1;
}

bool CPSock::SendMessageA()
{
	if (!Sock || !pSendBuffer)
	{
		nSendPosition = 0;
		nSentPosition = 0;
		return false;
	}

	if (nSentPosition > 0)
		RefreshSendBuffer();

	if (nSendPosition <= SEND_BUFFER_SIZE && nSendPosition >= 0)
	{
		if (nSentPosition > nSendPosition || nSentPosition >= SEND_BUFFER_SIZE || nSentPosition < 0)
		{
			nSendPosition = 0;
			nSentPosition = 0;
		}

#if defined(_WIN32)
		int tSend = send(Sock, &pSendBuffer[nSentPosition], nSendPosition - nSentPosition, 0);
		if (tSend == SOCKET_ERROR)
			WSAGetLastError();
		else
			nSentPosition += tSend;
#else
		int tSend = tm_net::send_bytes(Sock, &pSendBuffer[nSentPosition], nSendPosition - nSentPosition);
		if (tSend > 0)
			nSentPosition += tSend;
#endif

		if (nSentPosition >= nSendPosition && tSend != SOCKET_ERROR)
		{
			nSendPosition = 0;
			nSentPosition = 0;
			return true;
		}

		return nSendPosition < SEND_BUFFER_SIZE;
	}

	nSendPosition = 0;
	nSentPosition = 0;
	return false;
}

int CPSock::SendOneMessage(char* Msg, int Size)
{
	AddMessage(Msg, Size);
	return SendMessageA();
}

int CPSock::SendOneMessageKeyword(char* Msg, int Size, int Keyword)
{
	AddMessage(Msg, Size, Keyword);
	return SendMessageA();
}

int CPSock::AddMessage2(char* pMsg, int Size)
{
	if (!Sock || !pMsg || !pSendBuffer)
		return 0;

	return tmclient_append_raw_send_buf(
		reinterpret_cast<const uint8_t*>(pMsg),
		static_cast<int32_t>(Size),
		reinterpret_cast<uint8_t*>(pSendBuffer),
		reinterpret_cast<int32_t*>(&nSendPosition));
}

char* CPSock::ReadMessage2(int* ErrorCode, int* ErrorType)
{
	if (!pRecvBuffer || !pMsgBuffer)
	{
		if (ErrorCode)
			*ErrorCode = 0;
		return nullptr;
	}

	int32_t len = tmclient_read_raw_message(
		reinterpret_cast<const uint8_t*>(pRecvBuffer),
		reinterpret_cast<int32_t*>(&nRecvPosition),
		reinterpret_cast<int32_t*>(&nProcPosition),
		reinterpret_cast<uint8_t*>(pMsgBuffer),
		reinterpret_cast<int32_t*>(ErrorCode),
		reinterpret_cast<int32_t*>(ErrorType));

	return len > 0 ? pMsgBuffer : nullptr;
}

void CPSock::RefreshRecvBuffer()
{
	if (!pRecvBuffer)
		return;
	tmclient_compact_buffer(
		reinterpret_cast<uint8_t*>(pRecvBuffer),
		RECV_BUFFER_SIZE,
		reinterpret_cast<int32_t*>(&nRecvPosition),
		reinterpret_cast<int32_t*>(&nProcPosition));
}

void CPSock::RefreshSendBuffer()
{
	if (!pSendBuffer)
		return;
	tmclient_compact_buffer(
		reinterpret_cast<uint8_t*>(pSendBuffer),
		SEND_BUFFER_SIZE,
		reinterpret_cast<int32_t*>(&nSendPosition),
		reinterpret_cast<int32_t*>(&nSentPosition));
}
