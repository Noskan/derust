#include "common/Platform.h"

#include <cctype>
#include <cstdarg>
#include <chrono>
#include <cstdio>
#include <thread>

namespace
{
unsigned int g_RandState = 1;

// Relógio virtual (W2ClockSetVirtual): o tick e a hora de parede do início, mais o que já andou.
bool g_VirtualClock = false;
unsigned int g_VirtualTick = 0;
time_t g_VirtualWall = 0;
unsigned long long g_VirtualElapsedMs = 0;
}

int W2Rand()
{
	g_RandState = g_RandState * 214013u + 2531011u;
	return (int)((g_RandState >> 16) & 0x7FFF);
}

void W2Srand(unsigned int seed)
{
	g_RandState = seed;
}

bool W2Format(char* buf, size_t size, const char* fmt, ...)
{
	va_list ap;
	va_start(ap, fmt);
	int n = vsnprintf(buf, size, fmt, ap);
	va_end(ap);
	return n >= 0 && (size_t)n < size;
}

void ServerAlert(const char* text, const char* caption)
{
	std::fprintf(stderr, "[%s] %s\n", caption ? caption : "", text ? text : "");
	std::fflush(stderr);
}

unsigned int W2TickCount()
{
	if (g_VirtualClock)
		return g_VirtualTick + (unsigned int)g_VirtualElapsedMs;
	auto since = std::chrono::steady_clock::now().time_since_epoch();
	return (unsigned int)std::chrono::duration_cast<std::chrono::milliseconds>(since).count();
}

time_t W2Time()
{
	if (g_VirtualClock)
		return g_VirtualWall + (time_t)(g_VirtualElapsedMs / 1000);
	return time(nullptr);
}

void W2ClockSetVirtual(unsigned int tick, time_t wall)
{
	g_VirtualClock = true;
	g_VirtualTick = tick;
	g_VirtualWall = wall;
	g_VirtualElapsedMs = 0;
}

void W2ClockAdvance(unsigned int ms)
{
	g_VirtualElapsedMs += ms;
}

void W2SleepMs(unsigned int ms)
{
	std::this_thread::sleep_for(std::chrono::milliseconds(ms));
}

char* W2StrUpper(char* s)
{
	for (char* p = s; *p; ++p)
		*p = (char)std::toupper((unsigned char)*p);
	return s;
}
