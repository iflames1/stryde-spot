// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Script} from "forge-std/Script.sol";
import {console2} from "forge-std/console2.sol";
import {StrydeEscrow} from "../src/StrydeEscrow.sol";
import {IERC20} from "../src/interfaces/IERC20.sol";

/// @notice Deploy the multi-slot escrow to QDay Aevum Testnet (chain 44005).
///
/// Usage:
///   forge script script/Deploy.s.sol:Deploy \
///     --rpc-url "$ESCROW_RPC_URL" \
///     --broadcast
///
/// The deployer key comes from `PRIVATE_KEY_EVM` — the same platform wallet the
/// API uses to settle automatic tasks. Passing it here means one key owns both
/// the deployment and the operator role, which is deliberate for a testnet and
/// must not be copied to a production key layout.
///
/// `OPERATOR_ADDRESS` overrides the operator when a separate address should be
/// able to settle. `TUSD8_ADDRESS` defaults to the official test stablecoin.
contract Deploy is Script {
    address internal constant DEFAULT_TUSD8 = 0x456569838f1d43009A91ebA4263147Afd7233483;

    function run() external returns (StrydeEscrow escrow) {
        address token = vm.envOr("TUSD8_ADDRESS", DEFAULT_TUSD8);

        // Read as a string: the key is usually written `0x`-prefixed, which
        // `vm.envOr` cannot parse as a `uint256`.
        string memory raw = vm.envOr("PRIVATE_KEY_EVM", string(""));
        if (bytes(raw).length != 0 && !_startsWith0x(raw)) {
            raw = string.concat("0x", raw);
        }
        uint256 key = bytes(raw).length == 0 ? 0 : vm.parseUint(raw);
        address deployer = key == 0 ? msg.sender : vm.addr(key);

        address operator = vm.envOr("OPERATOR_ADDRESS", deployer);

        if (key == 0) {
            vm.startBroadcast();
        } else {
            vm.startBroadcast(key);
        }
        escrow = new StrydeEscrow(IERC20(token), operator);
        vm.stopBroadcast();

        console2.log("StrydeEscrow deployed at", address(escrow));
        console2.log("Token", token);
        console2.log("Operator", operator);
        console2.log("Funder of a task funds it in StrydeSpot; slots are paid per place.");
    }

    /// Whether a string is already `0x`-prefixed.
    function _startsWith0x(string memory value) private pure returns (bool) {
        bytes memory raw = bytes(value);
        return raw.length >= 2 && raw[0] == 0x30 && raw[1] == 0x78;
    }
}
