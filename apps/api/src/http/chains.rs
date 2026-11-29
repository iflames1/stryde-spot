//! Blockchain metadata.
//!
//! Public, unauthenticated, and deliberately static: a client needs to know
//! which network to switch to before it can call anything else, and it needs
//! that answer to come from one place rather than from a hard-coded table in
//! each client. Adding a chain is an entry here.

use serde::Serialize;
use utoipa::ToSchema;

/// One supported network.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Chain {
    /// Chain id as used in EIP-155 and in wallet metadata.
    pub chain_id: u64,
    pub name: &'static str,
    /// Short name for display in a network switcher.
    pub short_name: &'static str,
    pub rpc_url: &'static str,
    pub explorer_url: &'static str,
    /// Native currency, as a wallet expects it.
    pub native_currency: NativeCurrency,
    /// Where a contributor can get test funds. Mainnet has no faucet.
    pub faucet_url: Option<&'static str>,
    pub testnet: bool,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NativeCurrency {
    pub name: &'static str,
    pub symbol: &'static str,
    pub decimals: u8,
}

/// QDay Aevum testnet. Chain id 44005.
///
/// The only network the product settles on: the stablecoin and the escrow
/// contract live here. The network is an implementation detail of settlement,
/// not a choice the interface offers.
const AEVUM_TESTNET: Chain = Chain {
    chain_id: 44005,
    name: "QDay Aevum Testnet",
    short_name: "aevum",
    rpc_url: "https://rpc-test.qday.info",
    explorer_url: "https://explorer-test.qday.info",
    native_currency: NativeCurrency {
        name: "tQDAY",
        symbol: "tQDAY",
        decimals: 18,
    },
    faucet_url: Some("https://faucet.qday.info/en"),
    testnet: true,
};

/// Every supported network.
pub const SUPPORTED_CHAINS: &[Chain] = &[AEVUM_TESTNET];

/// Look up a chain by id. Used by wallet signature verification, which must
/// reject a signature produced for a network the platform does not serve.
pub fn chain_by_id(chain_id: u64) -> Option<&'static Chain> {
    SUPPORTED_CHAINS.iter().find(|c| c.chain_id == chain_id)
}

/// Whether the platform serves this chain.
pub fn is_supported(chain_id: u64) -> bool {
    chain_by_id(chain_id).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settlement_network_is_described() {
        let aevum = chain_by_id(44005).expect("aevum");
        assert_eq!(aevum.rpc_url, "https://rpc-test.qday.info");
        assert_eq!(aevum.explorer_url, "https://explorer-test.qday.info");
        assert_eq!(aevum.native_currency.symbol, "tQDAY");
        assert!(aevum.testnet);
    }

    #[test]
    fn chain_ids_are_unique() {
        let ids: std::collections::HashSet<u64> =
            SUPPORTED_CHAINS.iter().map(|c| c.chain_id).collect();

        assert_eq!(ids.len(), SUPPORTED_CHAINS.len());
    }

    #[test]
    fn an_unsupported_chain_is_not_served() {
        assert!(is_supported(44005));
        assert!(
            !is_supported(1),
            "Ethereum mainnet is not a StrydeSpot chain"
        );
        assert!(!is_supported(0));
    }

    #[test]
    fn every_chain_uses_eighteen_decimals() {
        // Native gas currencies are 18-decimal. A mismatch here would show up as
        // a balance that is off by orders of magnitude.
        for chain in SUPPORTED_CHAINS {
            assert_eq!(chain.native_currency.decimals, 18, "{}", chain.name);
        }
    }

    #[test]
    fn only_testnets_publish_a_faucet() {
        for chain in SUPPORTED_CHAINS {
            assert_eq!(
                chain.faucet_url.is_some(),
                chain.testnet,
                "{} must have a faucet exactly when it is a testnet",
                chain.name
            );
        }
    }
}
