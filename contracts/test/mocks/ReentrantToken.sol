// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {MockERC20} from "./MockERC20.sol";
import {StrydeEscrow} from "../../src/StrydeEscrow.sol";

/// @notice A token that calls back into the escrow during the settlement
/// transfer, to prove the reentrancy guard holds.
contract ReentrantToken is MockERC20 {
    StrydeEscrow public escrow;
    bytes32 public attackTask;
    bytes32 public attackHash;
    bool public armed;

    function arm(StrydeEscrow escrow_, bytes32 taskId, bytes32 evidenceHash) external {
        escrow = escrow_;
        attackTask = taskId;
        attackHash = evidenceHash;
        armed = true;
    }

    function transfer(address to, uint256 amount) public override returns (bool) {
        if (armed) {
            armed = false;
            // The inner call must revert; the outer call then propagates it.
            escrow.settle(attackTask, attackHash);
        }

        return super.transfer(to, amount);
    }
}
