/// @file Rejects.h
/// @brief `w2_tmsrv_rejects_total{handler,motivo}`: os pedidos de cliente que um handler recusou
///        (docs/TESTES.md, T4; o alerta de pico em deploy/prometheus/rules/derust.yml).
///
/// O ProcessClientMessage abre o pedido (TmRejectScope) com o nome do handler. Dentro dele:
///   - o SendClientMessage para o próprio jogador conta a mensagem da g_pMessageStringTable que é
///     recusa, com o nome `_NN_` como motivo (as de sucesso, recompensa ou sorteio perdido não
///     contam: o pedido foi aceito);
///   - TmReject("motivo") conta as recusas sem mensagem da tabela (texto fixo, recusa calada).
/// Cada pedido conta uma recusa no máximo, a primeira. Os rótulos são limitados (W2_REJECT_SLOTS
/// séries, W2_REJECT_PER_HANDLER motivos por handler; o resto cai em `outro`), para um cliente
/// adulterado não encher o Prometheus.
#ifndef _TMSRV_REJECTS_
#define _TMSRV_REJECTS_

#define W2_REJECT_SLOTS			512
#define W2_REJECT_PER_HANDLER	32

/// @brief O pedido de cliente que está sendo tratado. Guarda e devolve o anterior (um handler que
///        chama o ProcessClientMessage por dentro não mistura as contas).
class TmRejectScope
{
public:
	/// @param conn o jogador; @p client FALSE para mensagens internas (não contam).
	TmRejectScope(int conn, int type, int client);
	~TmRejectScope();
	TmRejectScope(const TmRejectScope&) = delete;
	TmRejectScope& operator=(const TmRejectScope&) = delete;

private:
	const char* m_handler;
	int m_conn;
	int m_type;
	bool m_counted;
};

/// @brief Recusa do pedido atual. `motivo` em snake_case ([A-Za-z0-9_], o resto vira `_`).
void TmReject(const char* motivo);

/// @brief Chamado pelo SendClientMessage: conta a mensagem se ela é uma recusa da tabela e vai para
///        o jogador do pedido atual.
void TmRejectMessage(int conn, const char* message);

/// @brief Nome do handler do tipo de pacote (o do Exec_MSG_ que o trata), ou nullptr se nenhum trata.
const char* TmHandlerName(int type);

/// @brief Nome `_NN_` da mensagem (sem o prefixo), ou nullptr.
const char* TmMessageName(int id);

/// @brief A mensagem conta como recusa (não é sucesso, recompensa, aviso ou sorteio perdido).
bool TmMessageIsRefusal(int id);

/// @brief O texto das recusas no formato do Prometheus (W2MetricsSetExtra).
int TmRejectsRender(char* out, int size);

/// @brief Contagem de uma série (os testes). nullptr em `motivo` soma o handler todo.
double TmRejectCount(const char* handler, const char* motivo);

/// @brief Zera as contagens (os testes).
void TmRejectsReset();

#endif
