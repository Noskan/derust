/*
*   Copyright (C) {2015}  {VK, Charles TheHouse}
*
*   This program is free software: you can redistribute it and/or modify
*   it under the terms of the GNU General Public License as published by
*   the Free Software Foundation, either version 3 of the License, or
*   (at your option) any later version.
*
*   This program is distributed in the hope that it will be useful,
*   but WITHOUT ANY WARRANTY; without even the implied warranty of
*   MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
*   GNU General Public License for more details.
*
*   You should have received a copy of the GNU General Public License
*   along with this program.  If not, see [http://www.gnu.org/licenses/].
*
*   Contact at:
*/

#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <arpa/inet.h>
#include <netinet/in.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>

#include "common/CPSock.h"
#include "common/Basedef.h"
#include "common/EventLoop.h"

int ConnectPort = 0;

unsigned char pKeyWord[512] = { // 7.xx keys
	0x84, 0x87, 0x37, 0xd7, 0xea, 0x79, 0x91, 0x7d, 0x4b, 0x4b, 0x85, 0x7d, 0x87, 0x81, 0x91, 0x7c, 0x0f, 0x73, 0x91, 0x91, 0x87, 0x7d, 0x0d, 0x7d, 0x86, 0x8f, 0x73, 0x0f, 0xe1, 0xdd, 0x85, 0x7d,
	0x05, 0x7d, 0x85, 0x83, 0x87, 0x9c, 0x85, 0x33, 0x0d, 0xe2, 0x87, 0x19, 0x0f, 0x79, 0x85, 0x86, 0x37, 0x7d, 0xd7, 0xdd, 0xe9, 0x7d, 0xd7, 0x7d, 0x85, 0x79, 0x05, 0x7d, 0x0f, 0xe1, 0x87, 0x7e,
	0x23, 0x87, 0xf5, 0x79, 0x5f, 0xe3, 0x4b, 0x83, 0xa3, 0xa2, 0xae, 0x0e, 0x14, 0x7d, 0xde, 0x7e, 0x85, 0x7a, 0x85, 0xaf, 0xcd, 0x7d, 0x87, 0xa5, 0x87, 0x7d, 0xe1, 0x7d, 0x88, 0x7d, 0x15, 0x91,
	0x23, 0x7d, 0x87, 0x7c, 0x0d, 0x7a, 0x85, 0x87, 0x17, 0x7c, 0x85, 0x7d, 0xac, 0x80, 0xbb, 0x79, 0x84, 0x9b, 0x5b, 0xa5, 0xd7, 0x8f, 0x05, 0x0f, 0x85, 0x7e, 0x85, 0x80, 0x85, 0x98, 0xf5, 0x9d,
	0xa3, 0x1a, 0x0d, 0x19, 0x87, 0x7c, 0x85, 0x7d, 0x84, 0x7d, 0x85, 0x7e, 0xe7, 0x97, 0x0d, 0x0f, 0x85, 0x7b, 0xea, 0x7d, 0xad, 0x80, 0xad, 0x7d, 0xb7, 0xaf, 0x0d, 0x7d, 0xe9, 0x3d, 0x85, 0x7d,
	0x87, 0xb7, 0x23, 0x7d, 0xe7, 0xb7, 0xa3, 0x0c, 0x87, 0x7e, 0x85, 0xa5, 0x7d, 0x76, 0x35, 0xb9, 0x0d, 0x6f, 0x23, 0x7d, 0x87, 0x9b, 0x85, 0x0c, 0xe1, 0xa1, 0x0d, 0x7f, 0x87, 0x7d, 0x84, 0x7a,
	0x84, 0x7b, 0xe1, 0x86, 0xe8, 0x6f, 0xd1, 0x79, 0x85, 0x19, 0x53, 0x95, 0xc3, 0x47, 0x19, 0x7d, 0xe7, 0x0c, 0x37, 0x7c, 0x23, 0x7d, 0x85, 0x7d, 0x4b, 0x79, 0x21, 0xa5, 0x87, 0x7d, 0x19, 0x7d,
	0x0d, 0x7d, 0x15, 0x91, 0x23, 0x7d, 0x87, 0x7c, 0x85, 0x7a, 0x85, 0xaf, 0xcd, 0x7d, 0x87, 0x7d, 0xe9, 0x3d, 0x85, 0x7d, 0x15, 0x79, 0x85, 0x7d, 0xc1, 0x7b, 0xea, 0x7d, 0xb7, 0x7d, 0x85, 0x7d,
	0x85, 0x7d, 0x0d, 0x7d, 0xe9, 0x73, 0x85, 0x79, 0x05, 0x7d, 0xd7, 0x7d, 0x85, 0xe1, 0xb9, 0xe1, 0x0f, 0x65, 0x85, 0x86, 0x2d, 0x7d, 0xd7, 0xdd, 0xa3, 0x8e, 0xe6, 0x7d, 0xde, 0x7e, 0xae, 0x0e,
	0x0f, 0xe1, 0x89, 0x7e, 0x23, 0x7d, 0xf5, 0x79, 0x23, 0xe1, 0x4b, 0x83, 0x0c, 0x0f, 0x85, 0x7b, 0x85, 0x7e, 0x8f, 0x80, 0x85, 0x98, 0xf5, 0x7a, 0x85, 0x1a, 0x0d, 0xe1, 0x0f, 0x7c, 0x89, 0x0c,
	0x85, 0x0b, 0x23, 0x69, 0x87, 0x7b, 0x23, 0x0c, 0x1f, 0xb7, 0x21, 0x7a, 0x88, 0x7e, 0x8f, 0xa5, 0x7d, 0x80, 0xb7, 0xb9, 0x18, 0xbf, 0x4b, 0x19, 0x85, 0xa5, 0x91, 0x80, 0x87, 0x81, 0x87, 0x7c,
	0x0f, 0x73, 0x91, 0x91, 0x84, 0x87, 0x37, 0xd7, 0x86, 0x79, 0xe1, 0xdd, 0x85, 0x7a, 0x73, 0x9b, 0x05, 0x7d, 0x0d, 0x83, 0x87, 0x9c, 0x85, 0x33, 0x87, 0x7d, 0x85, 0x0f, 0x87, 0x7d, 0x0d, 0x7d,
	0xf6, 0x7e, 0x87, 0x7d, 0x88, 0x19, 0x89, 0xf5, 0xd1, 0xdd, 0x85, 0x7d, 0x8b, 0xc3, 0xea, 0x7a, 0xd7, 0xb0, 0x0d, 0x7d, 0x87, 0xa5, 0x87, 0x7c, 0x73, 0x7e, 0x7d, 0x86, 0x87, 0x23, 0x85, 0x10,
	0xd7, 0xdf, 0xed, 0xa5, 0xe1, 0x7a, 0x85, 0x23, 0xea, 0x7e, 0x85, 0x98, 0xad, 0x79, 0x86, 0x7d, 0x85, 0x7d, 0xd7, 0x7d, 0xe1, 0x7a, 0xf5, 0x7d, 0x85, 0xb0, 0x2b, 0x37, 0xe1, 0x7a, 0x87, 0x79,
	0x84, 0x7d, 0x73, 0x73, 0x87, 0x7d, 0x23, 0x7d, 0xe9, 0x7d, 0x85, 0x7e, 0x02, 0x7d, 0xdd, 0x2d, 0x87, 0x79, 0xe7, 0x79, 0xad, 0x7c, 0x23, 0xda, 0x87, 0x0d, 0x0d, 0x7b, 0xe7, 0x79, 0x9b, 0x7d,
	0xd7, 0x8f, 0x05, 0x7d, 0x0d, 0x34, 0x8f, 0x7d, 0xad, 0x87, 0xe9, 0x7c, 0x85, 0x80, 0x85, 0x79, 0x8a, 0xc3, 0xe7, 0xa5, 0xe8, 0x6b, 0x0d, 0x74, 0x10, 0x73, 0x33, 0x17, 0x0d, 0x37, 0x21, 0x19
};
//Server.cpp
extern unsigned int CurrentTime;
extern unsigned int LastSendTime;
void   Log (char *String1, char *String2 , unsigned int ip);


//////////////////////////////////////////////////////////////////////////
//
//             CPSock,  ~CPSock
//
// Receive buffer and transmit buffer is allocated.
// Send and receive buffer pointer is reset Bubba
//////////////////////////////////////////////////////////////////////////

CPSock::CPSock()
{	
	Sock = 0;
	Init = 0;
	pSendBuffer      = (char *)malloc(SEND_BUFFER_SIZE);
	pRecvBuffer      = (char *)malloc(RECV_BUFFER_SIZE);
	pMsgBuffer       = (char *)malloc(MAX_MESSAGE_SIZE);	// o malloc alinha para qualquer tipo

	nSendPosition    = 0;
	nSentPosition    = 0;
	nSendBufferSize  = SEND_BUFFER_SIZE;
	nSendBufferMax   = SEND_BUFFER_SIZE;
	nRecvPosition    = 0;
	nProcPosition    = 0;	
}

void CPSock::SetMaxSendBuffer(int maxSize)
{
	if (maxSize >= nSendBufferSize)
		nSendBufferMax = maxSize;
}

CPSock::~CPSock()
{   
	if (pSendBuffer	!= NULL)    
		free(pSendBuffer);

    if (pRecvBuffer != NULL)   
		free(pRecvBuffer);

	if (pMsgBuffer != NULL)
		free(pMsgBuffer);
}

BOOL CPSock::CloseSocket()
{	
	nSendPosition    = 0;
	nSentPosition    = 0;
	nRecvPosition    = 0;
	nProcPosition    = 0;
	Init             = 0;

    if (Sock != 0) 
		W2CloseSocket(Sock);

	Sock = 0;

	return TRUE;
}

/////////////////////////////////////////////////////////////////////////
//
//							StartListen
//
// Listening socket (LSock) Listen to begin with.
// Connection should be connected to the NET_ACCEPT channel.
// If successful LSock, a failure FALSE (0) is returned.
/////////////////////////////////////////////////////////////////////////

int CPSock::StartListen(int ip, int port, int channel)
{      
	   
	sockaddr_in	local_sin;
	char		Temp[256];
	int			tSock = socket(AF_INET, SOCK_STREAM, 0);

	if(tSock == -1) 
	{	
		ServerAlert("Initialize socket fail", "ERROR");

		return FALSE;
	}
    
	gethostname(Temp, 256);
	local_sin.sin_family		= AF_INET;
	local_sin.sin_addr.s_addr	= ip;		//INADDR_ANY;
	local_sin.sin_port			= htons((unsigned short int)port);       

	// Sem SO_REUSEADDR, o bind falha enquanto houver conexões em TIME_WAIT na porta (cerca de 60 s
	// depois de derrubar o servidor), e reiniciar logo em seguida não sobe.
	int reuse = 1;
	setsockopt(tSock, SOL_SOCKET, SO_REUSEADDR, (const char*)&reuse, sizeof(reuse));

	if(bind(tSock, (struct sockaddr *)&local_sin, sizeof(local_sin)) == -1)
	{	
		ServerAlert("Binding fail", "ERROR");
		W2CloseSocket(tSock);

		return FALSE;
	}

	if(listen(tSock, MAX_PENDING_CONNECTS) < 0)
	{	
		ServerAlert("Listen fail", "ERROR");
		W2CloseSocket(tSock);

		return FALSE;
	}

	if(W2LoopWatch(tSock, channel, W2_NET_ACCEPT) > 0)
	{	
		ServerAlert("W2LoopWatch fail", "ERROR");
		W2CloseSocket(tSock);

		return FALSE;
	}

	Sock = tSock;

	return tSock;
}

int CPSock::ConnectServer(char *HostAddr, int Port, int ip, int channel)
{      
	sockaddr_in InAddr;	//Connect
	sockaddr_in local_sin; // Bind local IP

	memset(&InAddr, 0, sizeof(InAddr));
	memset(&local_sin,	0,	sizeof(local_sin));

	nSendPosition = 0;
	nSentPosition = 0;
	nRecvPosition = 0;
	nProcPosition = 0;

	if(Sock != 0) 
		CloseSocket();

	InAddr.sin_addr.s_addr	= inet_addr(HostAddr);
  	InAddr.sin_family		= AF_INET;
	InAddr.sin_port			= htons((unsigned short)Port);

	int tSock = socket(AF_INET, SOCK_STREAM, 0);

	if(tSock == -1) 
    {	
		ServerAlert("Initialize socket fail", "ERROR");
		return 0;
	}
	
    local_sin.sin_family		= AF_INET;
    local_sin.sin_addr.s_addr	= ip;
  	local_sin.sin_port			= 0;      

	if(bind(tSock, (struct sockaddr *)&local_sin, sizeof(local_sin)) == -1)
    {	
		ConnectPort += 10;
		local_sin.sin_port = htons((unsigned short int)(ConnectPort + 5000));

		if(bind(tSock, (struct sockaddr *)&local_sin, sizeof(local_sin)) == -1)
		{	
			ConnectPort += 10;
			local_sin.sin_port = htons((unsigned short int)(ConnectPort + 5000));

			if(bind(tSock, (struct sockaddr *)&local_sin, sizeof(local_sin)) == -1)
			{	
				ServerAlert("Binding fail", "ERROR");
				W2CloseSocket(tSock);

				return 0;
			}
		}
	}

	if(tSock == -1)	
		return 0;

	if(connect(tSock, (sockaddr*)&InAddr, sizeof(InAddr)) < 0)       
	{	
		W2CloseSocket(tSock);
		Sock = 0;

		return 0;
	}

	if(W2LoopWatch(tSock, channel, W2_NET_READ | W2_NET_CLOSE) > 0) 
	{	
		W2CloseSocket(tSock);
		Sock = 0;

		return 0;
	}

	Sock = tSock;

	unsigned int InitCode = INITCODE;
	send(tSock, (char*)&InitCode, 4, 0);

	Init = 1;

	return tSock;
}

int CPSock::ConnectBillServer(char *HostAddr, int Port, int ip, int channel)
{
	char msg[256];	

	sockaddr_in remote_sin;
	sockaddr_in local_sin;
	int         tSock;

	nRecvPosition = 0;
	nSendPosition = 0;
	nProcPosition = 0;

    if(Sock != 0) 
		CloseSocket();
	
	tSock = socket(AF_INET, SOCK_STREAM, 0);

	if(tSock == -1) 
		return 0;

	local_sin.sin_family		= AF_INET;
	local_sin.sin_addr.s_addr	= ip;
	local_sin.sin_port			= 0;    

	if(bind(tSock, (struct sockaddr *)&local_sin, sizeof(local_sin)) == -1)
	{	
		local_sin.sin_port = htons((unsigned short int)(ConnectPort + 6000));

		if(bind(tSock, (struct sockaddr *)&local_sin, sizeof(local_sin)) == -1)
		{	
			ConnectPort += 10;
			local_sin.sin_port = htons((unsigned short int)(ConnectPort + 6000));

			if(bind(tSock, (struct sockaddr *)&local_sin, sizeof(local_sin)) == -1)
			{	
				ServerAlert("Binding fail", "ERROR");	
				W2CloseSocket(tSock);

				return 0;
			}
		}
	}

	sprintf(msg, "sock:%d ip:%d.%d.%d.%d port:%d-%d", tSock, ((unsigned char*)&local_sin.sin_addr)[0], ((unsigned char*)&local_sin.sin_addr)[1], 
		((unsigned char*)&local_sin.sin_addr)[2], ((unsigned char*)&local_sin.sin_addr)[3], local_sin.sin_port, ConnectPort); 

	ConnectPort++;

	remote_sin.sin_addr.s_addr	 = inet_addr(HostAddr);
	remote_sin.sin_family		 = AF_INET;
	remote_sin.sin_port			 = htons((unsigned short)Port);  

	if(connect(tSock, (sockaddr*)&remote_sin, sizeof(remote_sin)) < 0)       
	{	
		sprintf(msg, "sock:%d ip:%d.%d.%d.%d port:%d-%d", tSock, ((unsigned char*)&remote_sin.sin_addr)[0], ((unsigned char*)&remote_sin.sin_addr)[1], 
			((unsigned char*)&remote_sin.sin_addr)[2], ((unsigned char*)&remote_sin.sin_addr)[3], remote_sin.sin_port, Port); 

		W2CloseSocket(tSock);
		Sock = 0;

		return 0;
	}

	sprintf(msg, "sock:%d ip:%d.%d.%d.%d port:%d-%d", tSock, ((unsigned char*)&remote_sin.sin_addr)[0], ((unsigned char*)&remote_sin.sin_addr)[1], 
		((unsigned char*)&remote_sin.sin_addr)[2], ((unsigned char*)&remote_sin.sin_addr)[3], remote_sin.sin_port, Port);

    if(W2LoopWatch(tSock, channel, W2_NET_READ | W2_NET_CLOSE) > 0) 
	{	
		W2CloseSocket(tSock);
		Sock = 0;

		return 0;
	}

	Sock = tSock;

	return tSock;
}

BOOL CPSock::Receive()
{
	if (nProcPosition > 0)
		RefreshRecvBuffer();

	int Rest = RECV_BUFFER_SIZE - nRecvPosition;
	if (Rest <= 0)
	{
		errno = ENOBUFS;
		return FALSE;
	}

	int tReceiveSize = recv(Sock, (char*)(pRecvBuffer + nRecvPosition), Rest, 0);

	if (tReceiveSize == 0)
	{
		errno = 0;
		return FALSE;
	}
	if (tReceiveSize < 0)
		return FALSE;

	nRecvPosition = nRecvPosition + tReceiveSize;

	return TRUE;
}

/*
	 nRecvPosition = Final do ultimo pacote
	 nProcPosition = Começo do ultimo pacote
*/
char* CPSock::ReadMessage(int *ErrorCode, int *ErrorType)
{
	*ErrorCode = 0;

	if(nProcPosition >= nRecvPosition)
	{	
		nRecvPosition = 0;
		nProcPosition = 0;

		return 0;
	}

	//  Init packet authentication
	if(Init == 0)
	{	
		if(nRecvPosition - nProcPosition < 4) 
			return 0;

		int InitCode = *((unsigned int *)(pRecvBuffer + nProcPosition));

		if(InitCode != INITCODE)
		{	
			*ErrorCode = 2;
			*ErrorType = InitCode;

			return 0;
		}

		Init = 1;
		nProcPosition += 4;
	}

	//	Check received message is larger than HEADER
	if	(nRecvPosition - nProcPosition < sizeof(HEADER)) 
		return 0;

	//	Check full message arrived
	// Os campos do cabeçalho podem estar em qualquer endereço do buffer: lidos com memcpy, que
	// não exige alinhamento (o cast para unsigned int* é comportamento indefinido).
	unsigned short	Size;
	memcpy(&Size, pRecvBuffer + nProcPosition, sizeof(Size));
	unsigned char	iKeyWord	= *((unsigned char  *) (pRecvBuffer + nProcPosition + 2));
	unsigned char	KeyWord		= pKeyWord[iKeyWord * 2];
	unsigned char	CheckSum	= *((unsigned char  *) (pRecvBuffer + nProcPosition + 3));
	unsigned int	SockType;
	memcpy(&SockType, pRecvBuffer + nProcPosition + 4, sizeof(SockType));
	unsigned int	SockID;
	memcpy(&SockID, pRecvBuffer + nProcPosition + 6, sizeof(SockID));

	if(Size > MAX_MESSAGE_SIZE || Size < sizeof(HEADER)) 
	{	
		nRecvPosition=	0;
		nProcPosition=	0;

		*ErrorCode   =	2;
		*ErrorType   =	Size;

		return 0;
	}

	unsigned int	Rest = nRecvPosition - nProcPosition;

	if (Size > Rest) 
		return 0;

	//	Get message
	// Copiada para o pMsgBuffer, alinhado: no pRecvBuffer ela começa onde a anterior terminou, e
	// os handlers a leem como struct (o UBSan acusou o MSG_CNFCharacterLogin do DBSrv num endereço
	// múltiplo de 4, com 30 jogadores entrando juntos).
	char *pMsg = pMsgBuffer;
	memcpy(pMsg, pRecvBuffer + nProcPosition, Size);

	nProcPosition = nProcPosition + Size;

	if(nRecvPosition <= nProcPosition) 
	{	
		nRecvPosition = 0;
		nProcPosition = 0;
	}

	// Compare check_sum in packet
	unsigned char Sum1 = 0;
	unsigned char Sum2 = 0;

	int	pos = KeyWord;

	for	(int i = 4; i < Size; i++, pos++)
	{	
		int rst = pos%256;

		Sum2 += pMsg[i];

		unsigned char Trans = pKeyWord[rst * 2 + 1];

		int mod = i&0x3;

		if  (mod == 0) 
			pMsg[i] = pMsg[i] - (Trans << 1);

		if  (mod == 1) 
			pMsg[i] = pMsg[i] + (Trans >> 3);

		if  (mod == 2) 
			pMsg[i] = pMsg[i] - (Trans << 2);

		if  (mod == 3) 
			pMsg[i] = pMsg[i] + (Trans >> 5);

		Sum1 += pMsg[i];
	}

	unsigned char Sum = Sum2 - Sum1;

	// return packet, even check_sum not match
	if	(Sum != CheckSum)
	{	
		*ErrorCode	= 1;
		*ErrorType  = Size;

		return pMsg;
	} 

	return pMsg;
}

char* CPSock::ReadBillMessage(int *ErrorCode, int *ErrorType)
{     
	 *ErrorCode = 0;
	 *ErrorType = 0; 

	 if (nProcPosition >= nRecvPosition)
	 { 
		 nRecvPosition = 0;
	     nProcPosition = 0;

		 return 0;
	 }
	 
	 if (nRecvPosition - nProcPosition < g_cGame) // 196
		 return 0;

	 char *pMsg = &(pRecvBuffer[nProcPosition]);

	 nProcPosition = nProcPosition + g_cGame;

	 if(nRecvPosition <= nProcPosition) 
	 {  
		 nRecvPosition = 0;
		 nProcPosition = 0;
	 }

	 return pMsg;
}

BOOL CPSock::SendBillMessage(char *Msg)
{ 
	if (nSendPosition + g_cGame >= nSendBufferSize ) 
		return FALSE;

	for (int i = 0; i < g_cGame; i++)
		pSendBuffer[nSendPosition + i] = Msg[i];

	 nSendPosition = nSendPosition + g_cGame;

	 BOOL Err = SendMessage();

     return Err;
}

BOOL CPSock::AddMessage(char *pMsg, int Size)
{
	char temp[256];
	HEADER *pSMsg = (HEADER *)pMsg;

	if (nSendPosition + Size >= nSendBufferSize && nSentPosition > 0)
		RefreshSendBuffer();

	if (nSendPosition + Size >= nSendBufferSize && nSendBufferMax > nSendBufferSize &&
		nSendPosition + Size < nSendBufferMax)
	{
		int needed = nSendPosition + Size + 1;
		int next = nSendBufferSize;
		while (next < needed && next < nSendBufferMax)
			next = (next <= nSendBufferMax / 2) ? next * 2 : nSendBufferMax;
		if (next >= needed)
		{
			char *grown = (char *)realloc(pSendBuffer, (size_t)next);
			if (grown != NULL)
			{
				pSendBuffer = grown;
				nSendBufferSize = next;
			}
		}
	}

	if(nSendPosition + Size >= nSendBufferSize)	
	{	
		sprintf(temp, "err,add buffer full %d %d %d %d", nSendPosition, Size, pSMsg->Type, Sock);
		Log(temp, "-system", 0);

		return FALSE;
	}

	// check socket valid
	if	(Sock <= 0)
	{
		sprintf(temp, "err,add buffer invalid %d %d %d %d", nSendPosition, Size, pSMsg->Type, Sock);
		Log(temp, "-system", 0);

		return FALSE;
	}
	
	unsigned char iKeyWord  =	W2Rand()%256;
	unsigned char KeyWord	=	pKeyWord[iKeyWord * 2];
	unsigned char CheckSum	=	0;
	pSMsg->Size				=	Size;
	pSMsg->KeyWord			=	iKeyWord;
	pSMsg->CheckSum			=	CheckSum;
	pSMsg->ClientTick		=	CurrentTime;
	LastSendTime			=	CurrentTime;

#ifdef _PACKET_DEBUG
	MSG_STANDARD *debug = (MSG_STANDARD*)pMsg;

	if(BASE_CheckPacket(debug))
	{
		sprintf(temp, "**PACKET_DEBUG** Type:%d Size:%d", debug->Type, debug->Size);
        Log(temp, "-system", 0);
	}
#endif 

	unsigned char Sum1 = 0;
	unsigned char Sum2 = 0;
 	int			  pos  = KeyWord;

	for (int i = 4; i < Size; i++, pos++)
	{	
		Sum1 += pMsg[i];

		int rst = pos%256;

		unsigned char Trans = pKeyWord[rst * 2 + 1];

		int mod = i&0x3;

		if  (mod == 0) 
			pSendBuffer[nSendPosition + i] = pMsg[i] + (Trans << 1); 

		if  (mod == 1) 
			pSendBuffer[nSendPosition + i] = pMsg[i] - (Trans >> 3);

		if  (mod == 2)
			pSendBuffer[nSendPosition + i] = pMsg[i] + (Trans << 2);

		if  (mod == 3) 
			pSendBuffer[nSendPosition + i] = pMsg[i] - (Trans >> 5);

		Sum2 += pSendBuffer[nSendPosition + i];
	}
	
	CheckSum = Sum2 - Sum1;
	pSMsg->CheckSum = CheckSum;

	memcpy(pSendBuffer + nSendPosition, pMsg, 4);
	
	nSendPosition = nSendPosition + Size;
	
	return TRUE;
}

void CPSock::RefreshRecvBuffer()
{
	int left = nRecvPosition - nProcPosition;
	if (left <= 0)
	{
		nProcPosition = 0;
		nRecvPosition = 0;
		return;
	}

	if (nProcPosition > 0)
		memmove(pRecvBuffer, pRecvBuffer + nProcPosition, left);

	nProcPosition = 0;
	nRecvPosition = left;
}

void CPSock::RefreshSendBuffer()
{
	int left = nSendPosition - nSentPosition;
	if (left <= 0)
	{
		nSentPosition = 0;
		nSendPosition = 0;
		return;
	}

	if (nSentPosition > 0)
		memmove(pSendBuffer, pSendBuffer + nSentPosition, left);

	nSentPosition = 0;
	nSendPosition = left;
}

BOOL CPSock::SendMessage()
{
	#ifdef _PACKET_DEBUG
	char temp[256] = { 0, };
	#endif 

	if (Sock <= 0)
	{
		nSendPosition = 0;
		nSentPosition = 0;

		return FALSE;
	}

	if (nSentPosition > 0)
		RefreshSendBuffer();

	if (nSendPosition > nSendBufferSize || nSendPosition < 0)
	{
		#ifdef _PACKET_DEBUG
		sprintf(temp, "err send1 %d %d %d", nSendPosition, nSentPosition, Sock);
		Log(temp, "-system", 0);
		#endif

		nSendPosition = 0;
		nSentPosition = 0;
		W2LoopWantWrite((int)Sock, false);

		return FALSE;
	}

	if (nSentPosition > nSendPosition || nSentPosition >= nSendBufferSize || nSentPosition < 0)
	{
		#ifdef _PACKET_DEBUG
		sprintf(temp, "err send2 %d %d %d", nSendPosition, nSentPosition, Sock);
		Log(temp, "-system", 0);
		#endif

		nSendPosition = 0;
		nSentPosition = 0;
	}

	if (nSendPosition <= 0)
	{
		W2LoopWantWrite((int)Sock, false);
		return TRUE;
	}

	int err = 0;
	int Left = nSendPosition - nSentPosition;
	int tSend = send(Sock, pSendBuffer + nSentPosition, Left, MSG_NOSIGNAL);

	if (tSend > 0)
		nSentPosition += tSend;
	else if (tSend == -1)
	{
		err = errno;
		if (err != EAGAIN && err != EWOULDBLOCK && err != EINTR)
		{
			W2LoopWantWrite((int)Sock, false);
			return FALSE;
		}
	}

	if (nSentPosition >= nSendPosition)
	{
		nSendPosition = 0;
		nSentPosition = 0;
		W2LoopWantWrite((int)Sock, false);

		return TRUE;
	}

	W2LoopWantWrite((int)Sock, true);
	return TRUE;
}

BOOL CPSock::SendOneMessage(char* Msg, int Size)
{
	if (!AddMessage(Msg, Size))
	{
		SendMessage();
		return FALSE;
	}

	return SendMessage();
}

BOOL CPSock::DrainSend(int timeoutMs)
{
	if (Sock == 0)
		return FALSE;

	unsigned int start = W2TickCount();
	while (Sock != 0 && nSendPosition > nSentPosition)
	{
		if (!SendMessage())
			return FALSE;
		if (nSendPosition <= nSentPosition)
			break;

		int elapsed = (int)(W2TickCount() - start);
		if (elapsed >= timeoutMs)
			return FALSE;

		int rem = timeoutMs - elapsed;
		pollfd pfd{};
		pfd.fd = (int)Sock;
		pfd.events = POLLOUT;
		int pr = poll(&pfd, 1, rem < 100 ? rem : 100);
		if (pr < 0 && errno != EINTR)
			return FALSE;
		if (pr > 0 && (pfd.revents & (POLLERR | POLLHUP | POLLNVAL)))
			return FALSE;
	}
	return TRUE;
}
