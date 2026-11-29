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
    function run() external returns (MockERC20 token, StrydeEscrow escrow) {
        uint64 refundDelay = uint64(vm.envOr("REFUND_DELAY_SECONDS", uint256(1 days)));

        vm.startBroadcast();
        token = new MockERC20();
        escrow = new StrydeEscrow(token, refundDelay);
        vm.stopBroadcast();

        console2.log("Mock tUSD8 deployed at", address(token));
        console2.log("StrydeEscrow deployed at", address(escrow));
    }
}
