// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {MockERC20} from "./MockERC20.sol";
import {StrydeEscrow} from "../../src/StrydeEscrow.sol";

/// @notice A token that calls back into the escrow during the payout transfer,
/// to prove the reentrancy guard holds.
contract ReentrantToken is MockERC20 {
    StrydeEscrow public escrow;
    bytes32 public attackTask;
    uint32 public attackSlot;
    bytes32 public attackHash;
    bool public armed;

    function arm(bytes32 taskId, uint32 slot, bytes32 evidenceHash) external {
        attackTask = taskId;
        attackSlot = slot;
        attackHash = evidenceHash;
        armed = true;
    }

    function transfer(address to, uint256 amount) public override returns (bool) {
        if (armed) {
            armed = false;
            // The inner call must revert; the outer call then propagates it.
            escrow.paySlot(attackTask, attackSlot, to, attackHash);
        }

        return super.transfer(to, amount);
    }
}
