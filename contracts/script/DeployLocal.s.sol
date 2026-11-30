// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Script} from "forge-std/Script.sol";
import {console2} from "forge-std/console2.sol";
import {StrydeEscrow} from "../src/StrydeEscrow.sol";
import {MockERC20} from "../test/mocks/MockERC20.sol";

/// @notice Deploy a local demo: a six-decimal mock token and the escrow that
/// uses it. For `anvil` and for a fully local end-to-end run; never for Aevum.
///
///   anvil
///   forge script script/DeployLocal.s.sol:DeployLocal \
///     --rpc-url http://127.0.0.1:8545 \
///     --private-key $ANVIL_PRIVATE_KEY \
///     --broadcast
contract DeployLocal is Script {
    function run() external returns (MockERC20 token, StrydeEscrow escrow, address operator) {
        string memory raw = vm.envOr("PRIVATE_KEY_EVM", string(""));
        if (bytes(raw).length != 0 && !_startsWith0x(raw)) {
            raw = string.concat("0x", raw);
        }
        uint256 key = bytes(raw).length == 0 ? 0 : vm.parseUint(raw);
        operator = key == 0 ? msg.sender : vm.addr(key);

        if (key == 0) {
            vm.startBroadcast();
        } else {
            vm.startBroadcast(key);
        }
        token = new MockERC20();
        escrow = new StrydeEscrow(token, operator);
        vm.stopBroadcast();

        console2.log("Mock tUSD8 deployed at", address(token));
        console2.log("StrydeEscrow deployed at", address(escrow));
        console2.log("Operator", operator);
    }

    /// Whether a string is already `0x`-prefixed.
    function _startsWith0x(string memory value) private pure returns (bool) {
        bytes memory raw = bytes(value);
        return raw.length >= 2 && raw[0] == 0x30 && raw[1] == 0x78;
    }
}
