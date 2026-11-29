// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Script} from "forge-std/Script.sol";
import {console2} from "forge-std/console2.sol";
import {StrydeEscrow} from "../src/StrydeEscrow.sol";
import {IERC20} from "../src/interfaces/IERC20.sol";

/// @notice Deploy the escrow to QDay Aevum Testnet (chain 44005).
///
/// Usage:
///   forge script script/Deploy.s.sol:Deploy \
///     --rpc-url "$AEVUM_RPC_URL" \
///     --private-key "$DEPLOYER_PRIVATE_KEY" \
///     --broadcast
///
/// `TUSD8_ADDRESS` defaults to the official test stablecoin. `REFUND_DELAY`
/// defaults to fourteen days, which is the window a funder must wait before
/// reclaiming an assigned task that never produced evidence.
contract Deploy is Script {
    address internal constant DEFAULT_TUSD8 = 0x456569838f1d43009A91ebA4263147Afd7233483;

    function run() external returns (StrydeEscrow escrow) {
        address token = vm.envOr("TUSD8_ADDRESS", DEFAULT_TUSD8);
        uint64 refundDelay = uint64(vm.envOr("REFUND_DELAY_SECONDS", uint256(14 days)));

        vm.startBroadcast();
        escrow = new StrydeEscrow(IERC20(token), refundDelay);
        vm.stopBroadcast();

        console2.log("StrydeEscrow deployed at", address(escrow));
        console2.log("Token", token);
        console2.log("Refund delay (seconds)", refundDelay);
    }
}
