// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {StrydeEscrow} from "../src/StrydeEscrow.sol";

/// @notice Guards the compiled bytecode against opcodes the target chain cannot run.
///
/// QDay Aevum Testnet supports PUSH0 (Shanghai) but not Cancun. A build targeting
/// Cancun compiles fine and deploys fine, then reverts with
/// `invalid opcode: MCOPY` inside the first function that copies memory. That is
/// exactly what happened to the first deployment: `fundTask` encodes a call to the
/// token, so every funding attempt consumed its whole gas limit and produced an
/// empty, reverted receipt.
///
/// Nothing in the Solidity source shows this; it is a property of the compiler
/// target. Scanning the runtime bytecode is the only place it can be caught
/// before a user's transaction is the thing that discovers it.
contract EvmCompatibilityTest is Test {
    // Cancun opcodes. Solidity emits MCOPY for memory copies and TLOAD/TSTORE
    // only when transient storage is used; BLOBHASH and BLOBBASEFEE are listed
    // for completeness rather than expectation.
    uint8 internal constant TLOAD = 0x5c;
    uint8 internal constant TSTORE = 0x5d;
    uint8 internal constant MCOPY = 0x5e;
    uint8 internal constant BLOBHASH = 0x49;
    uint8 internal constant BLOBBASEFEE = 0x4a;

    function testRuntimeUsesNoOpcodeNewerThanShanghai() public view {
        // `type(C).runtimeCode` is unavailable because the contract has
        // immutables, so the artifact's deployed bytecode is read instead.
        bytes memory code = vm.getDeployedCode("StrydeEscrow.sol:StrydeEscrow");

        assertGt(code.length, 0, "runtime code should exist");

        for (uint256 i = 0; i < code.length; i++) {
            uint8 op = uint8(code[i]);

            // Bytes following a PUSH are data, not opcodes. Skipping them is what
            // keeps this from reporting an address or a selector as an opcode.
            if (op >= 0x60 && op <= 0x7f) {
                i += op - 0x5f;
                continue;
            }

            if (op == MCOPY) {
                revert("runtime code contains MCOPY: set evm_version = \"shanghai\"");
            }
            if (op == TLOAD || op == TSTORE) {
                revert("runtime code uses transient storage: target chain cannot run it");
            }
            if (op == BLOBHASH || op == BLOBBASEFEE) {
                revert("runtime code uses a Cancun blob opcode: target chain cannot run it");
            }
        }
    }

    /// The scan above is only meaningful if it can actually see the opcode it
    /// forbids, so it is checked against a known-good input too: PUSH0 must be
    /// found in the same bytecode. If the walker were wrong, this would fail.
    function testTheScannerCanSeePushZero() public view {
        bytes memory code = vm.getDeployedCode("StrydeEscrow.sol:StrydeEscrow");
        bool found;

        for (uint256 i = 0; i < code.length; i++) {
            uint8 op = uint8(code[i]);

            if (op >= 0x60 && op <= 0x7f) {
                i += op - 0x5f;
                continue;
            }

            if (op == 0x5f) {
                found = true;
                break;
            }
        }

        assertTrue(found, "a Shanghai build should contain PUSH0");
    }
}
