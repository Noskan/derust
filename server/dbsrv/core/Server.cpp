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


#include <arpa/inet.h>
#include <cerrno>
#include <netdb.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <stdlib.h>
#include <stdio.h> 
#include <fcntl.h>
#include <fcntl.h>
#include <unistd.h>
#include <sys/types.h>
#include <sys/stat.h>
#include <sys/timeb.h>
#include <string.h>        
#include <time.h>

#include "common/Basedef.h"
#include "common/CPSock.h"
#include "common/ItemEffect.h"
#include "net/CUser.h"
#include "persistence/CFileDB.h"
#include "core/ServerMetrics.h"
#include "core/Server.h"
#include "persistence/W2DbClient.h"
#include "persistence/CRanking.h"
#include "core/CReadFiles.h"

int ServerIndex = -1;
int CurrentTransInfo = 0;
int Sapphire = 8;
int MinCounter = 0;
int SecCounter = 0;
int HourCounter = 0;
int TransperCharacter = 0;
unsigned int CurrentTime = 0;
unsigned int LastSendTime = 0;

int UserConnection[MAX_SERVER] = {0,};

unsigned char LocalIP[4] = {0,};
unsigned int pAdminIP[MAX_ADMIN] = {0,};

int TransGuildConn[MAX_TRANS];
int TransGuildIndex[MAX_TRANS];

extern unsigned short g_pGuildWar[65536];
extern unsigned short g_pGuildAlly[65536];

extern char g_pServerList[MAX_SERVERGROUP][MAX_SERVERNUMBER][64];

char adminclientid[256];
char adminclientpass[256];

FILE *fLogFile;
FILE *fDayLogFile;

int		LastLogDay	  =	-1;
int		LastDayLogDay = -1;

CUser TempUser;

CUser pUser[MAX_SERVER];
CUser pAdmin[MAX_ADMIN];

CPSock AdminClient;
CPSock AdminSocket;
CPSock ListenSocket;

CFileDB cFileDB;

STRUCT_MOB g_pBaseSet[MAX_CLASS];
STRUCT_ITEMLOG ItemDayLog[MAX_ITEMLIST];

/// Comandos do operador: os itens do menu da janela do Windows, pelo FIFO de controle.
static void RegisterCommands()
{
	W2LoopAddCommand(IDC_EXIT, "Exit");
	W2LoopAddCommand(IDC_SHUTDOWNNP, "Reload MobBase");
}

int main() // Last Updated 19/01/2013
{
	W2LoopInit();
	RegisterCommands();

	BASE_InitModuleDir();
    BASE_InitializeBaseDef();

#pragma region Load Base Characters

	int handle = -1;

	handle = open("./BaseMob/TK", O_RDONLY);

	if(handle == -1)
	{
		ServerAlert("no TransKnight file", "BOOTING ERROR");

		return FALSE;
	}

	read(handle, &g_pBaseSet[0], sizeof(STRUCT_MOB));
	close(handle);


	handle = -1;

	handle = open("./BaseMob/FM", O_RDONLY);

	if(handle == -1)
	{
		ServerAlert("no Foema file", "BOOTING ERROR");

		return FALSE;
	}

	read(handle, &g_pBaseSet[1], sizeof(STRUCT_MOB));
	close(handle);

	handle = -1;

	handle = open("./BaseMob/BM", O_RDONLY);

	if(handle == -1)
	{
		ServerAlert("no BeastMaster file", "BOOTING ERROR");

		return FALSE;
	}

	read(handle, &g_pBaseSet[2], sizeof(STRUCT_MOB));
	close(handle);

	handle = -1;

	handle = open("./BaseMob/HT", O_RDONLY);

	if(handle == -1)
	{
		ServerAlert("no Huntress file", "BOOTING ERROR");

		return FALSE;
	}

	read(handle, &g_pBaseSet[3], sizeof(STRUCT_MOB));
	close(handle);

	g_pBaseSet[0].BaseScore = g_pBaseSet[0].CurrentScore;
	g_pBaseSet[1].BaseScore = g_pBaseSet[1].CurrentScore;
	g_pBaseSet[2].BaseScore = g_pBaseSet[2].CurrentScore;
	g_pBaseSet[3].BaseScore = g_pBaseSet[3].CurrentScore;

#pragma endregion

	StartLog("A");
	Log("start log", "-system", 0);

	memset(g_pGuildWar, 0, sizeof(g_pGuildWar));
	memset(g_pGuildAlly, 0, sizeof(g_pGuildAlly));

	ReadConfig();

	// Contas no w2db (W2DB_SOCKET ou w2db.txt): sem ele no ar, o DBSrv não sobe, para não cair nos
	// arquivos sem querer.
	if (!W2DbInit())
		return FALSE;

	int ret = 0;

	BASE_InitializeServerList();

	char name[256];
	int i = 0;

	struct addrinfo hints, *res = NULL, *p;

	memset(&hints, 0, sizeof(addrinfo));
	
	hints.ai_family = AF_INET;
	hints.ai_socktype = SOCK_STREAM;
	hints.ai_flags = AI_PASSIVE;

	gethostname(name, sizeof(name));

	if (getaddrinfo(name, NULL, &hints, &res) != 0)
		res = NULL;	// sem endereço: o laço não roda e o ServerIndex fica -1

	for (p = res; p != NULL; p = p->ai_next)
	{
		if (p->ai_family != AF_INET)
			continue;

		struct sockaddr_in *ipv4 = (struct sockaddr_in *)p->ai_addr;

		inet_ntop(p->ai_family, &(ipv4->sin_addr), name, sizeof(name));

		for (i = 0; i < MAX_SERVERGROUP; i++)
		{
			if (!strcmp(g_pServerList[i][0], name))
			{
				ServerIndex = i;

				sscanf(name, "%hhu.%hhu.%hhu.%hhu", &LocalIP[0], &LocalIP[1], &LocalIP[2], &LocalIP[3]);

				break;
			}
		}

		if (ServerIndex != -1)
			break;
	}

	if (res != NULL)
		freeaddrinfo(res);
    if(ServerIndex == -1)
    {	
		ServerAlert("Can't get Server Group Index LocalIP:", "");
		ServerAlert("Can't get Server Group Index TestServerIP:", g_pServerList[i][0]);

	   return TRUE;
    }

	CReadFiles::ImportItem();
	ReadTrandGuildInfo();

	for (int j = 0; j < MAX_SERVER; j++)
		pUser[j].cSock.SetMaxSendBuffer(16 * 1024 * 1024);

	ListenSocket.StartListen(0, DB_PORT, NET_ACCEPT);
	AdminSocket.StartListen(0, ADMIN_PORT, NET_ACCEPTADMIN);

	FILE *fp = fopen("redirect.txt", "rt");

	if(fp)	
	{	
		char sip[256];
		int  port;

		fscanf(fp, "%s %d %s %s", sip, &port, adminclientid, adminclientpass);
		fclose(fp);

		ret = AdminClient.ConnectServer(sip, port, INADDR_ANY, NET_READADMINCLIENT);

		if(ret == NULL)
		{	
			ServerAlert("there's redirect.txt but can't connect", "BOOTING ERROR");
			return FALSE;		
		}	
		else
		{	
			Log("sys redirection server connected","-system",0);
			TransperCharacter = 1;
		}
	}

	DbMetricsInit();

	W2LoopSetTimer(TIMER_SEC, 1000); 

	CReadFiles::ReadGuildInfo();

	return W2LoopRun(OnServerEvent);
}

void OnServerEvent(const W2Event& ev)
{
	switch (ev.code)    
	{

	case W2_EVENT_TIMER:
		{ 
			if(ev.id == TIMER_SEC) 
				ProcessSecTimer(); 
			else if(ev.id == TIMER_MIN) 
				ProcessMinTimer(); 
		} break;

	case NET_READADMINCLIENT:
		{
			if (ev.net == W2_NET_WRITE)
			{
				AdminClient.SendMessage();
				break;
			}
			if(ev.net != W2_NET_READ)
			{	
				Log("adminclient close fd read","-system",0);

				AdminClient.CloseSocket();

				break;
			}

			if(AdminClient.Receive() != 1)
			{	
				Log("adminclient %d close receive", "-system", 0);

				break;
			}

			char temp[256];	
			int Error;	
			int ErrorCode;

			while(1)
			{	
				char *Msg = AdminClient.ReadMessage(&Error, &ErrorCode); 

				if(Msg == NULL) 
					break;

				if(Error == 1 || Error == 2)
				{	
					sprintf(temp, "err wsa_ReadadminClient (%d),%d", Error, ErrorCode);
					Log(temp, "-system", 0);

					break;
				}

				int ret = ProcessAdminClientMessage(Msg);
			};
		}	break;

	case NET_READADMIN:
		{
			int User = GetAdminFromSocket(ev.fd);  

			if(User == -1)
			{	
				W2CloseSocket(ev.fd);

				Log("err, wsa_read unregistered sever socket", "-system", 0);

				break;
			} 

			if (ev.net == W2_NET_WRITE)
			{
				pAdmin[User].cSock.SendMessage();
				break;
			}

			if(ev.net != W2_NET_READ)
			{	
				char temp[256];
				sprintf(temp, "admin close fd %d", User);
				Log(temp, "-system", 0);

				pAdmin[User].cSock.CloseSocket();
				pAdmin[User].Mode = USER_EMPTY;
				pAdmin[User].Name[0] = 0;

				break;
			} 

		 	CurrentTime = W2TickCount();

			if(pAdmin[User].cSock.Receive() != 1)
			{	
				char temp[256];
				sprintf(temp, "admin %d close receive", User);
				Log(temp, "-system", 0);

				break;
			}

			char temp[256];
			int Error;
			int ErrorCode;

            while(1)  
			{	
				char *Msg = pAdmin[User].cSock.ReadMessage(&Error, &ErrorCode);

				if(Msg == NULL) 
					break;

	            #ifdef  _PACKET_DEBUG
				MSG_STANDARD * debug = (MSG_STANDARD*) Msg;

				if(BASE_CheckPacket(debug))
				{	
					sprintf(temp, "err packet Type:%d Size:%d", debug->Type, debug->Size);
					Log(temp, "-system", 0);
				}
				#endif

				if(Error == 1 || Error == 2)
				{	
					sprintf(temp, "err,wsa_Readadmin (%d),%d", Error, ErrorCode);
					Log(temp, "-system", 0);

					break;
				}

				int ret = ProcessAdminMessage(User, Msg);

				if(ret == FALSE) 
				{	
					pAdmin[User].cSock.CloseSocket();
					pAdmin[User].Mode = USER_EMPTY;
					pAdmin[User].Name[0] = 0;

					break;
				}
			}; 

		} break;

	case NET_READ:
		{
			int User = GetUserFromSocket(ev.fd);  

			if(User == -1)
			{	
				W2CloseSocket(ev.fd);

				Log("err wsa_read unregistered game server socket", "-system", 0);

				break;
			}

			if (ev.net == W2_NET_WRITE)
			{
				pUser[User].cSock.SendMessage();
				break;
			}

			if(ev.net != W2_NET_READ)
			{	
				char temp[256];
				sprintf(temp, "clo server fd %d", User);
				Log(temp, "-system", 0);

				pUser[User].cSock.CloseSocket();
				pUser[User].Mode = USER_EMPTY;

				break;
			}

			CurrentTime = W2TickCount();

			if(pUser[User].cSock.Receive() != 1)
			{	
				char temp[256];
				sprintf(temp, "clo, server receive %d", User);
				Log(temp, "-system", 0);
				Log(temp, "-system", 0);
				Log(temp, "-system", 0);

				pUser[User].cSock.nRecvPosition = 0;
				pUser[User].cSock.nProcPosition = 0;

				break;
			}

			char temp[256];
			int Error;
			int ErrorCode;

			do 
			{	
				char *Msg = pUser[User].cSock.ReadMessage(&Error, &ErrorCode); 

				if (Msg == NULL) 
					break;

				#ifdef  _PACKET_DEBUG
				MSG_STANDARD * debug = (MSG_STANDARD*) Msg;
				if(BASE_CheckPacket(debug))
				{	
					sprintf(temp, "**PACKET_DEBUG** Type:%d Size:%d", debug->Type, debug->Size);
					Log(temp, "-system", 0);
				}
				#endif

				if(Error == 1 || Error == 2)
				{	
					sprintf(temp, "err wsa_read (%d),%d", Error, ErrorCode);
					Log(temp, "-system", 0);

					break;
				} 

				ProcessClientMessage(User, Msg);
			} while(1);

		} break;

	case NET_ACCEPTADMIN:
		{
			 ReadAdmin();

			 if(ev.error)
			 {
				 Log("err,accept_admin accepting fails", "-system", 0);

				 break;
			 }

			 TempUser.AcceptUser(AdminSocket.Sock, NET_READADMIN);

			 unsigned char *cIP = (unsigned char *)&(TempUser.IP);
			 int User = -1;
			 int i = 0;

			 // Era i <= MAX_ADMIN: lia pAdmin[MAX_ADMIN], além do fim. Com -O2 o GCC usa esse
			 // comportamento indefinido para tirar o limite do laço, que varria a memória até cair.
			 for(i = 0; i < MAX_ADMIN; i++)
			 {   
				 if(pAdmin[i].IP == TempUser.IP) 
				 {
					 User = i;
					 break;
				 }
			 }

			 if(User == -1)
			 {
				 int i = 0;

				 for(i = 0; i < MAX_ADMIN; i++)
				 {	
					 int a, b, c, d; a = b = c = d = 0;

					 if(pAdminIP[i] == 0) 
						 continue;

					 if(pAdminIP[i] == TempUser.IP) 
					 {
						 User = i;
						 break;
					 }
				 }

				 if(i == MAX_ADMIN)
				 {	
					 TempUser.cSock.CloseSocket();

					 char temp[256];   
					 sprintf(temp, "err, wsa_acceptadmin request accept from  %d.%d.%d.%d", cIP[0], cIP[1], cIP[2], cIP[3]);
					 Log(temp, "-system", 0);
				 }
			 }

			 if(User >= 0 && User < MAX_ADMIN)
			 {
				 if(pAdmin[User].Mode != USER_EMPTY)
				 {	
					 char temp[256];
					 sprintf(temp, "err, wsa_acceptadmin not empty previous slot %d", i);
					 Log(temp, "-system", 0);

					 TempUser.cSock.CloseSocket();

					 pAdmin[User].cSock.CloseSocket();
					 pAdmin[User].Mode = USER_EMPTY;

					 break;
				 } 
			 }   
			 else
			 {   
				 Log("err,accept_admin unknown attempt", "-system", 0);

				 TempUser.cSock.CloseSocket();

				 break;
			 }
			 
			 if(User == -1)
			 {	
				 Log("err,accept_admin no empty", "-system", 0);
				 break;
			 } 

			 pAdmin[User].Level               = -1;
			 pAdmin[User].DisableID           = 0;
			 pAdmin[User].IP                  = TempUser.IP;
			 pAdmin[User].Mode                = TempUser.Mode;
			 pAdmin[User].Name[0]			 = 0;
			 pAdmin[User].cSock.Sock          = TempUser.cSock.Sock;
			 pAdmin[User].cSock.nRecvPosition = TempUser.cSock.nRecvPosition;
			 pAdmin[User].cSock.nProcPosition = TempUser.cSock.nProcPosition;
			 pAdmin[User].cSock.nSendPosition = TempUser.cSock.nSendPosition;

			 cIP = (unsigned char *)&(pAdmin[User].IP);

			 char tmp[100];
			 sprintf(tmp, "sys,wsa_acceptadmin %d.%d.%d.%d <%d>", cIP[0], cIP[1], cIP[2], cIP[3], User);
			 Log(tmp, "-system", 0);

			 pAdmin[User].Encode1 = W2Rand() % 10000;
			 pAdmin[User].Encode2 = W2Rand() % 10000;
			 
			 MSG_NPIDPASS sm;
			 memset(&sm, 0, sizeof(MSG_NPIDPASS));

			 sm.Type = _MSG_NPReqIDPASS;
			 sm.Size = sizeof(MSG_NPIDPASS);
			 sm.ID = 0;

			 sm.Encode1 = pAdmin[User].Encode1;
			 sm.Encode2 = pAdmin[User].Encode2;

			 pAdmin[User].cSock.SendOneMessage((char*)&sm, sizeof(MSG_NPIDPASS));
		} break;

	case NET_ACCEPT:
		{
			if(ev.error) 
			{	
				Log("err WSAGETSELECTERROR - accepting new client.", "-system", 0);
				break;
			}

			TempUser.AcceptUser(ListenSocket.Sock, NET_READ);

			unsigned char *cIP = (unsigned char *)&(TempUser.IP);

			char sIP[256]; 
			
			sprintf(sIP, "%d.%d.%d.%d", cIP[0], cIP[1], cIP[2], cIP[3]);

			int User = -1;

			for(int i = 0; i < MAX_SERVER; i++)
			{
				if(pUser[i].IP == TempUser.IP) 
				{
					User = i;
					break;
				}
			}

			if(User == -1)
			{ 
				int i = 1;

				for(; i < MAX_SERVERNUMBER; i++)
				{	
					if(!strcmp(g_pServerList[ServerIndex][i], sIP)) 
						break;
				}

				if(i == MAX_SERVERNUMBER)
				{	
					TempUser.cSock.CloseSocket();

					char temp[256];   
					W2Format(temp, sizeof(temp), "err wsa_accept request from  %s", sIP );

					Log(temp, "-system", 0);

					break;
				}

				User = i - 1;
			}
			else if(User >= 0 && User < MAX_SERVERNUMBER)
			{   
				if(pUser[User].Mode != USER_EMPTY)
				{	
					char temp[256];
					sprintf(temp, "err wsa_accept no previous slot %d", User );

					Log(temp, "-system", 0);

					TempUser.cSock.CloseSocket();
					TempUser.Mode = 0;

					pUser[User].cSock.CloseSocket();
					pUser[User].Mode = 0;

					break;
				}
			}
			else
			{
				Log("err wsa_accept unknown attempt", "-system", 0);
				TempUser.cSock.CloseSocket();
			}

			if(User == -1)
			{	
				Log("err wsa_accept no empty", "-system", 0);

				break;
			}

			if(cIP[0] == LocalIP[0] && cIP[1] == LocalIP[1] && cIP[2] == LocalIP[2])
			{
				pUser[User].IP                  = TempUser.IP;
				pUser[User].Mode                = TempUser.Mode;
				pUser[User].cSock.Sock          = TempUser.cSock.Sock;
				pUser[User].cSock.nRecvPosition = TempUser.cSock.nRecvPosition;
				pUser[User].cSock.nProcPosition = TempUser.cSock.nProcPosition;
				pUser[User].cSock.nSendPosition = TempUser.cSock.nSendPosition;
				pUser[User].cSock.nSentPosition = 0;

				cFileDB.SendDBSignalParm3(User, 0, _MSG_DBSetIndex, ServerIndex, Sapphire, User);

				for(int i = 0; i < 65536; i++)
				{
					if(GuildInfo[i].Citizen)
						cFileDB.SendGuildInfo(User, i);

					if(g_pGuildWar[i])
						cFileDB.SendDBSignalParm2(User, 0, _MSG_War, i, g_pGuildWar[i]);

					if(g_pGuildAlly[i])
						cFileDB.SendDBSignalParm2(User, 0, _MSG_GuildAlly, i, g_pGuildAlly[i]);
				}

				if(TransperCharacter)
					cFileDB.SendDBSignalParm2(User, 0, _MSG_TransperCharacter, 0, 0);

				break;
			}
			else
			{
				TempUser.cSock.CloseSocket();

				char temp[256];
				sprintf(temp, "err,wsa_accept outer ethernet IP: %d.%d.%d.%d", cIP[0], cIP[1], cIP[2], cIP[3]);

				Log(temp, "-system", 0);

				break;
			}
		  		

		} break;

	case W2_EVENT_COMMAND:
	{
		switch (ev.id)
		{
			case IDC_EXIT:
				W2LoopPostClose();
			break;

			case IDC_SHUTDOWNNP:
			{
#pragma region Load Base Characters

				int handle = -1;

				handle = open("./BaseMob/TK", O_RDONLY);

				if (handle == -1)
				{
					ServerAlert("no TransKnight file", "BOOTING ERROR");

					return;
				}

				read(handle, &g_pBaseSet[0], sizeof(STRUCT_MOB));
				close(handle);


				handle = -1;

				handle = open("./BaseMob/FM", O_RDONLY);

				if (handle == -1)
				{
					ServerAlert("no Foema file", "BOOTING ERROR");

					return;
				}

				read(handle, &g_pBaseSet[1], sizeof(STRUCT_MOB));
				close(handle);

				handle = -1;

				handle = open("./BaseMob/BM", O_RDONLY);

				if (handle == -1)
				{
					ServerAlert("no BeastMaster file", "BOOTING ERROR");

					return;
				}

				read(handle, &g_pBaseSet[2], sizeof(STRUCT_MOB));
				close(handle);

				handle = -1;

				handle = open("./BaseMob/HT", O_RDONLY);

				if (handle == -1)
				{
					ServerAlert("no Huntress file", "BOOTING ERROR");

					return;
				}

				read(handle, &g_pBaseSet[3], sizeof(STRUCT_MOB));
				close(handle);

				g_pBaseSet[0].BaseScore = g_pBaseSet[0].CurrentScore;
				g_pBaseSet[1].BaseScore = g_pBaseSet[1].CurrentScore;
				g_pBaseSet[2].BaseScore = g_pBaseSet[2].CurrentScore;
				g_pBaseSet[3].BaseScore = g_pBaseSet[3].CurrentScore;

#pragma endregion
			} break;
		}
	} break;

	case W2_EVENT_CLOSE:
		{	
			// No Windows, uma caixa com OK e Cancelar. Aqui o pedido (SIGTERM/SIGINT ou o comando
			// Exit) já é a decisão do operador: o texto fica como aviso no stderr.
			ServerAlert("Desligando servidor, não se esqueça de salvar as contas !", "Aviso !! Desligando Servidor !!");

			{
				// Escoa qualquer pacote de gravação que já esteja no socket do TMSrv antes de fechar.
				unsigned int drainStart = W2TickCount();
				bool more = true;
				while (more && (int)(W2TickCount() - drainStart) < 15000)
				{
					more = false;
					for (int j = 0; j < MAX_SERVER; j++)
					{
						if (pUser[j].Mode == USER_EMPTY || pUser[j].cSock.Sock == 0)
							continue;
						errno = 0;
						if (pUser[j].cSock.Receive())
						{
							more = true;
							int Error = 0, ErrorCode = 0;
							while (char *Msg = pUser[j].cSock.ReadMessage(&Error, &ErrorCode))
							{
								if (Error == 1 || Error == 2)
									break;
								ProcessClientMessage(j, Msg);
							}
						}
						else
						{
							int err = errno;
							if (err == EINTR)
								more = true;
							int Error = 0, ErrorCode = 0;
							while (char *Msg = pUser[j].cSock.ReadMessage(&Error, &ErrorCode))
							{
								if (Error == 1 || Error == 2)
									break;
								ProcessClientMessage(j, Msg);
							}
							if (err != EAGAIN && err != EWOULDBLOCK && err != EINTR)
							{
								pUser[j].cSock.CloseSocket();
								pUser[j].Mode = USER_EMPTY;
							}
						}
					}
				}
				for (int j = 0; j < MAX_SERVER; j++)
				{
					if (pUser[j].Mode != USER_EMPTY && pUser[j].cSock.Sock != 0)
						pUser[j].cSock.DrainSend(2000);
				}

				WriteConfig();

				if (fLogFile)
					fclose(fLogFile);

				DayLog_ExpLog();
				DayLog_ItemLog();

				W2LoopQuit(0);
			}	

			return;			

		} break;
	}
}

void ProcessClientMessage(int conn, char *msg)
{
	MSG_STANDARD *std = (MSG_STANDARD *)msg;

	if (!(std->Type & FLAG_GAME2DB) || (std->ID < 0) || (std->ID > MAX_USER)) 
	{	
		char temp[256];

		MSG_STANDARD *m = (MSG_STANDARD *)msg;

		sprintf(temp, "err,packet Type:%d ID:%d Size:%d KeyWord:%d", m->Type, m->ID, m->Size, m->KeyWord);

		Log(temp,"-system",0);

		return;
	}

	cFileDB.ProcessMessage(msg, conn);
}

void ProcessSecTimer()
{
	DbMetricsTick();

	for (int j = 0; j < MAX_SERVER; j++)
	{
		if (pUser[j].Mode != USER_EMPTY && pUser[j].cSock.Sock != 0 &&
			pUser[j].cSock.nSendPosition > pUser[j].cSock.nSentPosition)
			pUser[j].cSock.SendMessage();
	}

	CReadFiles::ImportUser();
	CReadFiles::UpdateUser();

	SecCounter++;

	if(SecCounter % 30 == 0) 
	{
		CReadFiles::ImportItem(); // Once every two minutes
		CReadFiles::ImportDonate();
	}

	if(SecCounter % 30 == 0)
	{
		CReadFiles::UpdateConnection();

		MinCounter++;

		if(MinCounter % 30 == 0)
		{
			CReadFiles::UpdateConnectionData();
			HourCounter++;
		}
	}

	if (SecCounter % 600 == 0)
	{
#pragma region Gerador de Ranking
		CReadFiles::WriteRanking();
#pragma endregion
	}
	struct tm when;
	time_t now;
	time(&now);
	when = *localtime(&now);

	if (when.tm_mday != LastLogDay)
		StartLog("A");

	if (when.tm_mday != LastDayLogDay)
	{
		DayLog_ItemLog();
		DayLog_ExpLog();
		LastDayLogDay = when.tm_mday;
	}
	if(when.tm_hour == 0 && when.tm_wday == 0 && when.tm_min == 0 && when.tm_sec == 0)
	{
		for(int i = 0; i < 65536;i++)
		{
			if(GuildInfo[i].Fame)
			{
				GuildInfo[i].Fame = 0;

				for(int j = 0; j < MAX_SERVER; j++)
				{
					if(pUser[j].cSock.Sock == 0)
						continue;

					if(pUser[j].Mode == 0)
						continue;

					cFileDB.SendGuildInfo(j, i);
				}
			}
		}

		CReadFiles::WriteGuildInfo();
	}
}

void ProcessMinTimer()
{

}


int GetUserFromSocket(int Sock)
{
	for(int i = 0; i < MAX_SERVER; i++)
	{   
		if(pUser[i].cSock.Sock == (unsigned)Sock) 
			return i;
	}

	return -1;
}

int GetAdminFromSocket(int Sock)
{
	for(int i = 0; i < MAX_ADMIN; i++)
	{   
		if(pAdmin[i].cSock.Sock == (unsigned)Sock) 
			return i;
	}

	return -1;
}

int GetEmptyUser()
{
	for(int i = 0; i < MAX_SERVER; i++)
	{   
		if(pUser[i].Mode == USER_EMPTY) 
			return i;
	}

	return -1;
}
