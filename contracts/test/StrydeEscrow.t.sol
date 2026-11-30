// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {StrydeEscrow} from "../src/StrydeEscrow.sol";
import {MockERC20} from "./mocks/MockERC20.sol";
import {ReentrantToken} from "./mocks/ReentrantToken.sol";

contract StrydeEscrowTest is Test {
    MockERC20 internal token;
    StrydeEscrow internal escrow;

    address internal funder = makeAddr("funder");
    address internal operator = makeAddr("operator");
    address internal alice = makeAddr("alice");
    address internal bob = makeAddr("bob");
    address internal stranger = makeAddr("stranger");

    bytes32 internal constant TASK = keccak256("stryde-task-1");
    bytes32 internal constant EVIDENCE_A = keccak256("evidence-a");
    bytes32 internal constant EVIDENCE_B = keccak256("evidence-b");
    uint256 internal constant PER_SLOT = 500_000_000; // 500 tUSD8, six decimals
    uint32 internal constant SLOTS = 3;

    event TaskFunded(
        bytes32 indexed taskId,
        address indexed funder,
        uint256 amountPerSlot,
        uint32 slots,
        bool operatorMayPay
    );
    event SlotPaid(
        bytes32 indexed taskId,
        uint32 indexed slotIndex,
        address indexed contributor,
        bytes32 evidenceHash,
        uint256 amount
    );
    event TaskRefunded(bytes32 indexed taskId, address indexed funder, uint256 amount);

    function setUp() public {
        token = new MockERC20();
        escrow = new StrydeEscrow(token, operator);

        token.mint(funder, 100 * PER_SLOT);
        vm.prank(funder);
        token.approve(address(escrow), type(uint256).max);
    }

    function _fund(bool operatorMayPay) internal {
        vm.prank(funder);
        escrow.fundTask(TASK, PER_SLOT, SLOTS, operatorMayPay);
    }

    function _paySlot(uint32 slot, address contributor, bytes32 evidence) internal {
        vm.prank(funder);
        escrow.paySlot(TASK, slot, contributor, evidence);
    }

    // ─── Funding ─────────────────────────────────────────────────────────────

    function testFundingLocksPerSlotTimesSlots() public {
        uint256 before = token.balanceOf(funder);

        vm.expectEmit(true, true, false, true, address(escrow));
        emit TaskFunded(TASK, funder, PER_SLOT, SLOTS, false);

        _fund(false);

        uint256 total = PER_SLOT * SLOTS;
        assertEq(token.balanceOf(funder), before - total);
        assertEq(token.balanceOf(address(escrow)), total);

        (
            address recordedFunder,
            uint256 perSlot,
            uint32 slots,
            uint32 paidSlots,
            bool operatorMayPay,
            uint8 status,
            uint64 fundedAt
        ) = escrow.getTask(TASK);

        assertEq(recordedFunder, funder);
        assertEq(perSlot, PER_SLOT);
        assertEq(slots, SLOTS);
        assertEq(paidSlots, 0);
        assertFalse(operatorMayPay);
        assertEq(status, uint8(StrydeEscrow.Status.Funded));
        assertGt(fundedAt, 0);
    }

    function testTaskCannotBeFundedTwice() public {
        _fund(false);

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.TaskAlreadyExists.selector);
        escrow.fundTask(TASK, PER_SLOT, SLOTS, false);
    }

    function testZeroAmountIsRefused() public {
        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.ZeroAmount.selector);
        escrow.fundTask(TASK, 0, SLOTS, false);
    }

    function testZeroSlotsAndTooManySlotsAreRefused() public {
        uint32 tooMany = escrow.MAX_SLOTS() + 1;

        vm.startPrank(funder);
        vm.expectRevert(StrydeEscrow.InvalidSlotCount.selector);
        escrow.fundTask(TASK, PER_SLOT, 0, false);

        vm.expectRevert(StrydeEscrow.InvalidSlotCount.selector);
        escrow.fundTask(TASK, PER_SLOT, tooMany, false);
        vm.stopPrank();
    }

    function testFundingWithoutAllowanceFails() public {
        vm.prank(stranger);
        vm.expectRevert(StrydeEscrow.TransferFailed.selector);
        escrow.fundTask(TASK, PER_SLOT, SLOTS, false);
    }

    // ─── Paying a slot ───────────────────────────────────────────────────────

    function testPayingASlotTransfersExactlyOneReward() public {
        _fund(false);

        uint256 before = token.balanceOf(alice);

        vm.expectEmit(true, true, true, true, address(escrow));
        emit SlotPaid(TASK, 0, alice, EVIDENCE_A, PER_SLOT);

        _paySlot(0, alice, EVIDENCE_A);

        assertEq(token.balanceOf(alice), before + PER_SLOT);
        assertEq(token.balanceOf(address(escrow)), PER_SLOT * (SLOTS - 1));

        (address contributor, bytes32 evidence, uint64 paidAt) = escrow.getSlot(TASK, 0);
        assertEq(contributor, alice);
        assertEq(evidence, EVIDENCE_A);
        assertGt(paidAt, 0);

        (,,, uint32 paidSlots,, uint8 status,) = escrow.getTask(TASK);
        assertEq(paidSlots, 1);
        assertEq(status, uint8(StrydeEscrow.Status.Funded), "one of three is not settled");
    }

    function testPayingEverySlotSettlesTheTask() public {
        _fund(false);

        _paySlot(0, alice, EVIDENCE_A);
        _paySlot(1, bob, EVIDENCE_B);

        (,,,,, uint8 status,) = escrow.getTask(TASK);
        assertEq(status, uint8(StrydeEscrow.Status.Funded));

        _paySlot(2, makeAddr("carol"), keccak256("evidence-c"));

        (,,, uint32 paidSlots,, uint8 settled,) = escrow.getTask(TASK);
        assertEq(paidSlots, SLOTS);
        assertEq(settled, uint8(StrydeEscrow.Status.Settled));
    }

    function testASlotCannotBePaidTwice() public {
        _fund(false);
        _paySlot(0, alice, EVIDENCE_A);

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.SlotAlreadyPaid.selector);
        escrow.paySlot(TASK, 0, bob, EVIDENCE_B);
    }

    function testSlotIndexBeyondTheCountIsRefused() public {
        _fund(false);

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.SlotOutOfRange.selector);
        escrow.paySlot(TASK, SLOTS, alice, EVIDENCE_A);
    }

    function testEvidenceMustBeNonZero() public {
        _fund(false);

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.ZeroEvidenceHash.selector);
        escrow.paySlot(TASK, 0, alice, bytes32(0));
    }

    function testContributorCannotBeTheFunder() public {
        _fund(false);

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.ContributorCannotBeFunder.selector);
        escrow.paySlot(TASK, 0, funder, EVIDENCE_A);
    }

    function testAStrangerCannotPayASlot() public {
        _fund(false);

        vm.prank(stranger);
        vm.expectRevert(StrydeEscrow.NotAuthorizedPayer.selector);
        escrow.paySlot(TASK, 0, alice, EVIDENCE_A);
    }

    // ─── The operator ────────────────────────────────────────────────────────

    function testTheOperatorPaysAnOptedInTask() public {
        _fund(true);

        uint256 before = token.balanceOf(alice);

        vm.prank(operator);
        escrow.paySlot(TASK, 0, alice, EVIDENCE_A);

        assertEq(token.balanceOf(alice), before + PER_SLOT);
    }

    function testTheOperatorCannotPayATaskThatDidNotOptIn() public {
        _fund(false);

        vm.prank(operator);
        vm.expectRevert(StrydeEscrow.NotAuthorizedPayer.selector);
        escrow.paySlot(TASK, 0, alice, EVIDENCE_A);
    }

    function testTheOperatorCannotRefund() public {
        _fund(true);

        vm.prank(operator);
        vm.expectRevert(StrydeEscrow.NotFunder.selector);
        escrow.refundTask(TASK);
    }

    function testTheOperatorCannotFund() public {
        vm.prank(operator);
        vm.expectRevert(StrydeEscrow.TransferFailed.selector);
        escrow.fundTask(TASK, PER_SLOT, SLOTS, true);
    }

    // ─── Refunds ─────────────────────────────────────────────────────────────

    function testFunderRefundsTheWholeDepositBeforeAnyPayout() public {
        _fund(false);

        uint256 before = token.balanceOf(funder);
        uint256 total = PER_SLOT * SLOTS;

        vm.expectEmit(true, true, false, true, address(escrow));
        emit TaskRefunded(TASK, funder, total);

        vm.prank(funder);
        escrow.refundTask(TASK);

        assertEq(token.balanceOf(funder), before + total);
        assertEq(token.balanceOf(address(escrow)), 0);

        (,,,,, uint8 status,) = escrow.getTask(TASK);
        assertEq(status, uint8(StrydeEscrow.Status.Refunded));
    }

    function testOnlyTheFunderRefunds() public {
        _fund(false);

        vm.prank(stranger);
        vm.expectRevert(StrydeEscrow.NotFunder.selector);
        escrow.refundTask(TASK);
    }

    function testRefundIsRefusedAfterAnySlotIsPaid() public {
        _fund(false);
        _paySlot(0, alice, EVIDENCE_A);

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.RefundAvailable.selector);
        escrow.refundTask(TASK);
    }

    function testASettledTaskCannotBeRefunded() public {
        _fund(false);
        _paySlot(0, alice, EVIDENCE_A);
        _paySlot(1, bob, EVIDENCE_B);
        _paySlot(2, makeAddr("carol"), keccak256("evidence-c"));

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.RefundAvailable.selector);
        escrow.refundTask(TASK);
    }

    function testARefundedTaskCannotBePaid() public {
        _fund(false);

        vm.prank(funder);
        escrow.refundTask(TASK);

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.TaskNotFunded.selector);
        escrow.paySlot(TASK, 0, alice, EVIDENCE_A);
    }

    // ─── Safety ──────────────────────────────────────────────────────────────

    function testAReentrantTokenCannotPayTwice() public {
        ReentrantToken hostile = new ReentrantToken();
        StrydeEscrow guarded = new StrydeEscrow(hostile, operator);

        hostile.mint(funder, PER_SLOT);
        vm.prank(funder);
        hostile.approve(address(guarded), type(uint256).max);

        vm.prank(funder);
        guarded.fundTask(TASK, PER_SLOT, 1, false);

        hostile.arm(TASK, 0, EVIDENCE_A);

        // The token's callback reverts on the guard; the escrow surfaces that
        // as a failed transfer. Either way the payout does not happen twice.
        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.TransferFailed.selector);
        guarded.paySlot(TASK, 0, alice, EVIDENCE_A);

        assertEq(hostile.balanceOf(alice), 0);
    }

    function testUnknownTasksReadAsEmpty() public view {
        (
            address funder_,
            uint256 perSlot,
            uint32 slots,
            uint32 paidSlots,
            bool operatorMayPay,
            uint8 status,
            uint64 fundedAt
        ) = escrow.getTask(keccak256("missing"));

        assertEq(funder_, address(0));
        assertEq(perSlot, 0);
        assertEq(slots, 0);
        assertEq(paidSlots, 0);
        assertFalse(operatorMayPay);
        assertEq(status, uint8(StrydeEscrow.Status.None));
        assertEq(fundedAt, 0);
        assertFalse(escrow.taskExists(keccak256("missing")));
    }

    function testConstructorRejectsAZeroToken() public {
        vm.expectRevert(StrydeEscrow.ZeroAddress.selector);
        new StrydeEscrow(MockERC20(address(0)), operator);
    }

    function testConstructorRejectsAZeroOperator() public {
        vm.expectRevert(StrydeEscrow.ZeroAddress.selector);
        new StrydeEscrow(token, address(0));
    }

    function testOnlyTheFundedTaskIsEverWritten() public {
        // A second task is independent: slots of one are not slots of another.
        bytes32 other = keccak256("other-task");

        vm.startPrank(funder);
        escrow.fundTask(TASK, PER_SLOT, 1, false);
        escrow.fundTask(other, PER_SLOT, 1, false);
        escrow.paySlot(TASK, 0, alice, EVIDENCE_A);
        vm.stopPrank();

        (address contributor,,) = escrow.getSlot(other, 0);
        assertEq(contributor, address(0));
    }
}
