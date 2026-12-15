#pragma once

#include <cstdint>
#include <vector>

#include "common/Basedef.h"

struct MSG_STANDARD;

/// Interface Dear ImGui do Mercado Global Offline (`0x03F2` / `0x03F3`).
/// Substitui a loja pessoal AFK (`AutoTrade`) pelo botão do menu e atalho `[F6]`.
class MarketHub
{
public:
	struct ListingEntry
	{
		int64_t id = 0;
		STRUCT_ITEM item{};
		uint8_t sanc = 0;
		uint8_t grade = 0;
		uint8_t category = 0;
		bool isStackable = false;
		uint16_t qtyLeft = 0;
		int64_t unitPrice = 0;
		uint32_t expiresInSecs = 0;
		char sellerName[17]{};
	};

	struct BuyOrderEntry
	{
		int64_t id = 0;
		int16_t itemIndex = 0;
		uint8_t category = 0;
		uint16_t quantity = 0;
		uint16_t quantityFilled = 0;
		int64_t unitPrice = 0;
		uint32_t expiresInSecs = 0;
		char buyerName[17]{};
	};

	struct DeliveryEntry
	{
		int64_t id = 0;
		STRUCT_ITEM item{};
		uint16_t quantity = 0;
		uint8_t sourceKind = 0; // 0=purchase, 1=buy_order, 2=cancel, 3=expired
		uint32_t ageSecs = 0;
	};

	struct SaleHistoryEntry
	{
		int16_t itemIndex = 0;
		uint8_t sanc = 0;
		uint8_t flags = 0; // bit0=buy_order, bit1=is_seller
		uint16_t quantity = 0;
		int64_t unitPrice = 0;
		int64_t totalPrice = 0;
		uint32_t ageSecs = 0;
	};

	struct PriceStatsData
	{
		bool valid = false;
		int16_t itemIndex = 0;
		int8_t sancFilter = -1;
		int64_t lowestActivePrice = 0;
		uint32_t activeListingCount = 0;
		int64_t highestBuyOrderPrice = 0;
		int64_t highestBuyOrderId = 0;
		uint32_t highestBuyOrderRemaining = 0;
		int64_t avgPrice7d = 0;
		int64_t avgPrice30d = 0;
		uint32_t volume7d = 0;
		std::vector<SaleHistoryEntry> recentSales;
	};

	MarketHub();
	~MarketHub();

	void Reset();
	void SetVisible(int bVisible);
	void ToggleFromMenu(int bInTown);
	int IsVisible() const { return m_bVisible ? 1 : 0; }
	int GetPendingDeliveriesCount() const { return static_cast<int>(m_myDeliveries.size()); }

	/// Processa pacote `MSG_MarketResp_Opcode` (`0x03F3`) vindo do TMSrv.
	void OnPacketMarketResp(const MSG_STANDARD* pStd);

	/// Renderiza (quando aberta) a janela principal do Mercado Global em estilo MMO.
	void RenderImGui(unsigned int dwServerTime);

private:
	void RenderHeaderBar(int village, unsigned int dwServerTime);
	void RenderBuyTab(int village);
	void RenderSellTab(int village);
	void RenderBuyOrdersTab(int village);
	void RenderMyTab(int village);
	void RenderModals(int village);

	void SendBrowseListings(uint16_t page);
	void SendBrowseBuyOrders(uint16_t page);
	void SendPriceStats(int16_t itemIndex, int8_t sancOpt);
	void SendMyDashboard();
	void SendCreateListing(uint8_t source, uint8_t slot, uint16_t qty, int64_t unitPrice, uint16_t durationHours);
	void SendBuyListing(int64_t listingId, uint16_t qty, int32_t extraGold);
	void SendCancelListing(int64_t listingId);
	void SendCreateBuyOrder(int16_t itemIndex, uint16_t qty, int64_t unitPrice, uint16_t durationHours, int32_t extraGold);
	void SendFillBuyOrder(int64_t orderId, uint8_t source, uint8_t slot, uint16_t qty);
	void SendCancelBuyOrder(int64_t orderId);
	void SendClaimDelivery(int64_t deliveryId);
	void SendDepositGold(uint8_t source, int32_t amount);
	void SendWithdrawGold(uint8_t dest, int32_t amount);

	void SetToast(const char* text, bool isError);

	bool m_bVisible = false;
	bool m_bDashboardLoaded = false;
	bool m_bClaimAllActive = false;
	uint32_t m_nextReqId = 1;
	uint8_t m_cityTaxPct = 5;
	int64_t m_walletBalance = 0;

	// Toast feedback
	char m_toastMsg[192]{};
	bool m_toastError = false;
	unsigned int m_toastExpireMs = 0;
	unsigned int m_lastServerTime = 0;

	// Tab 1: Comprar (Listings)
	char m_buySearch[64]{};
	int m_buyCategory = -1; // -1=all, 0..6
	int m_buyGrade = -1;    // -1=all, 1..6
	int m_buyMinSanc = -1;  // -1=all, 0..15
	int m_buyStatKind = 0;  // 0..6
	int m_buyStatMin = 0;
	char m_buyMaxPrice[32]{};
	int m_buySort = 0; // 0..3
	uint16_t m_buyPage = 0;
	uint32_t m_buyTotal = 0;
	std::vector<ListingEntry> m_listings;

	// Buy modal
	bool m_openBuyModal = false;
	ListingEntry m_modalListing{};
	int m_modalBuyQty = 1;

	// Tab 2: Vender
	int m_sellSource = 0; // 0=carry, 1=cargo
	int m_sellSelectedSlot = -1;
	int16_t m_sellLastStatsItem = 0;
	int8_t m_sellLastStatsSanc = -1;
	int m_sellQty = 1;
	char m_sellPriceBuf[32]{};
	int m_sellDurationIdx = 1; // 0=24h, 1=48h, 2=7d
	PriceStatsData m_priceStats{};

	// Tab 3: Ordens de Compra
	char m_boSearch[64]{};
	int m_boCategory = -1;
	uint16_t m_boPage = 0;
	uint32_t m_boTotal = 0;
	std::vector<BuyOrderEntry> m_buyOrders;

	// Create Buy Order modal
	bool m_openNewBoModal = false;
	char m_newBoItemSearch[64]{};
	int16_t m_newBoItemIndex = 413; // Poeira de Lac default
	int m_newBoQty = 10;
	char m_newBoPriceBuf[32]{};
	int m_newBoDurationIdx = 2; // 7d

	// Fill Buy Order modal
	bool m_openFillBoModal = false;
	BuyOrderEntry m_modalFillBo{};
	int m_fillBoQty = 1;
	int m_fillBoSource = 0;
	int m_fillBoSlot = -1;

	// Wallet Deposit / Withdraw modal
	bool m_openWalletModal = false;
	bool m_walletModalWithdraw = false;
	int m_walletModalSource = 0; // 0=carry, 1=cargo
	char m_walletAmountBuf[32]{};

	// Tab 4: Dashboard pessoal
	std::vector<ListingEntry> m_myListings;
	std::vector<BuyOrderEntry> m_myBuyOrders;
	std::vector<DeliveryEntry> m_myDeliveries;
	std::vector<SaleHistoryEntry> m_myHistory;
};
