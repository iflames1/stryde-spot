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

/// BOT Chain mainnet. Chain id 677.
const BOT_MAINNET: Chain = Chain {
    chain_id: 677,
    name: "BOT Chain",
    short_name: "bot",
    rpc_url: "https://rpc.botchain.ai",
    explorer_url: "https://scan.botchain.ai",
    native_currency: NativeCurrency {
        name: "BOT",
        symbol: "BOT",
        decimals: 18,
    },
    faucet_url: None,
    testnet: false,
};

/// BOT Chain testnet. Chain id 968.
const BOT_TESTNET: Chain = Chain {
    chain_id: 968,
    name: "BOT Chain Testnet",
    short_name: "bot-testnet",
    rpc_url: "https://rpc.bohr.life",
    explorer_url: "https://scan.bohr.life",
    native_currency: NativeCurrency {
        name: "tBOT",
        symbol: "tBOT",
        decimals: 18,
    },
    faucet_url: Some("https://faucet.botchain.ai/basic"),
    testnet: true,
};

/// Every supported network.
pub const SUPPORTED_CHAINS: &[Chain] = &[BOT_MAINNET, BOT_TESTNET];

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
    fn the_documented_networks_are_present() {
        let mainnet = chain_by_id(677).expect("mainnet");
        assert_eq!(mainnet.rpc_url, "https://rpc.botchain.ai");
        assert_eq!(mainnet.explorer_url, "https://scan.botchain.ai");
        assert_eq!(mainnet.native_currency.symbol, "BOT");
        assert!(!mainnet.testnet);
        assert!(mainnet.faucet_url.is_none());

        let testnet = chain_by_id(968).expect("testnet");
        assert_eq!(testnet.rpc_url, "https://rpc.bohr.life");
        assert_eq!(testnet.explorer_url, "https://scan.bohr.life");
        assert_eq!(testnet.native_currency.symbol, "tBOT");
        assert!(testnet.testnet);
        assert!(testnet.faucet_url.is_some());
    }

    #[test]
    fn chain_ids_are_unique() {
        let ids: std::collections::HashSet<u64> =
            SUPPORTED_CHAINS.iter().map(|c| c.chain_id).collect();

        assert_eq!(ids.len(), SUPPORTED_CHAINS.len());
    }

    #[test]
    fn an_unsupported_chain_is_not_served() {
        assert!(is_supported(677));
        assert!(is_supported(968));
        assert!(
            !is_supported(1),
            "Ethereum mainnet is not a StrydeSpot chain"
        );
        assert!(!is_supported(0));
    }

    #[test]
    fn every_chain_uses_eighteen_decimals() {
        // BOT and its ERC-20 tokens are 18-decimal. A mismatch here would show
        // up as a reward that is off by orders of magnitude.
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
