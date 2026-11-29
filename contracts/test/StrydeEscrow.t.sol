// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {Test} from "forge-std/Test.sol";
import {StrydeEscrow} from "../src/StrydeEscrow.sol";
import {IERC20} from "../src/interfaces/IERC20.sol";
import {MockERC20} from "./mocks/MockERC20.sol";
import {ReentrantToken} from "./mocks/ReentrantToken.sol";

contract StrydeEscrowTest is Test {
    MockERC20 internal token;
    StrydeEscrow internal escrow;

    address internal funder = makeAddr("funder");
    address internal contributor = makeAddr("contributor");
    address internal stranger = makeAddr("stranger");

    bytes32 internal constant TASK = keccak256("stryde-task-1");
    bytes32 internal constant EVIDENCE = keccak256("evidence-1");
    uint256 internal constant AMOUNT = 500_000_000; // 500 tUSD8, six decimals
    uint64 internal constant REFUND_DELAY = 14 days;

    event TaskFunded(bytes32 indexed taskId, address indexed funder, uint256 amount);
    event ContributorAssigned(bytes32 indexed taskId, address indexed contributor);
    event EvidenceSubmitted(
        bytes32 indexed taskId, address indexed contributor, bytes32 indexed evidenceHash
    );
    event TaskSettled(bytes32 indexed taskId, address indexed contributor, uint256 amount);
    event TaskRefunded(bytes32 indexed taskId, address indexed funder, uint256 amount);

    function setUp() public {
        token = new MockERC20();
        escrow = new StrydeEscrow(token, REFUND_DELAY);

        token.mint(funder, 10 * AMOUNT);
        vm.prank(funder);
        token.approve(address(escrow), type(uint256).max);
    }

    function _fund() internal {
        vm.prank(funder);
        escrow.fundTask(TASK, AMOUNT);
    }

    function _assigned() internal {
        _fund();
        vm.prank(funder);
        escrow.assignContributor(TASK, contributor);
    }

    function _withEvidence() internal {
        _assigned();
        vm.prank(contributor);
        escrow.submitEvidence(TASK, EVIDENCE);
    }

    function testFundingLocksTheExactAmountAndRecordsTheFunder() public {
        uint256 before = token.balanceOf(funder);

        vm.expectEmit(true, true, false, true, address(escrow));
        emit TaskFunded(TASK, funder, AMOUNT);

        _fund();

        assertEq(token.balanceOf(funder), before - AMOUNT);
        assertEq(token.balanceOf(address(escrow)), AMOUNT);

        (
            address recordedFunder,
            address recordedContributor,
            uint256 amount,
            bytes32 evidenceHash,
            uint8 status,
            uint64 fundedAt,,
        ) = escrow.getTask(TASK);

        assertEq(recordedFunder, funder);
        assertEq(recordedContributor, address(0));
        assertEq(amount, AMOUNT);
        assertEq(evidenceHash, bytes32(0));
        assertEq(status, uint8(StrydeEscrow.Status.Funded));
        assertEq(fundedAt, uint64(block.timestamp));
        assertTrue(escrow.taskExists(TASK));
    }

    function testTaskCannotBeFundedTwice() public {
        _fund();

        token.mint(funder, AMOUNT);
        vm.prank(funder);
        token.approve(address(escrow), type(uint256).max);

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.TaskAlreadyExists.selector);
        escrow.fundTask(TASK, AMOUNT);
    }

    function testZeroAmountIsRefused() public {
        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.ZeroAmount.selector);
        escrow.fundTask(TASK, 0);
    }

    function testZeroTaskIdIsRefused() public {
        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.InvalidTask.selector);
        escrow.fundTask(bytes32(0), AMOUNT);
    }

    function testFundingWithoutAllowanceFails() public {
        address poor = makeAddr("poor");
        token.mint(poor, AMOUNT);

        vm.prank(poor);
        vm.expectRevert(StrydeEscrow.TransferFailed.selector);
        escrow.fundTask(TASK, AMOUNT);
    }

    function testOnlyTheFunderAssignsAContributor() public {
        _fund();

        vm.prank(stranger);
        vm.expectRevert(StrydeEscrow.NotFunder.selector);
        escrow.assignContributor(TASK, contributor);
    }

    function testAssignmentMustFollowFunding() public {
        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.UnknownTask.selector);
        escrow.assignContributor(TASK, contributor);
    }

    function testContributorCannotBeTheFunder() public {
        _fund();

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.ContributorCannotBeFunder.selector);
        escrow.assignContributor(TASK, funder);
    }

    function testZeroContributorIsRefused() public {
        _fund();

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.ZeroAddress.selector);
        escrow.assignContributor(TASK, address(0));
    }

    function testAStrydeContributorIsRecorded() public {
        _fund();

        vm.expectEmit(true, true, false, true, address(escrow));
        emit ContributorAssigned(TASK, contributor);

        vm.prank(funder);
        escrow.assignContributor(TASK, contributor);

        (, address recorded,,, uint8 status,, uint64 assignedAt,) = escrow.getTask(TASK);

        assertEq(recorded, contributor);
        assertEq(status, uint8(StrydeEscrow.Status.Assigned));
        assertEq(assignedAt, uint64(block.timestamp));
    }

    function testOnlyTheAssignedContributorSubmitsEvidence() public {
        _assigned();

        vm.prank(stranger);
        vm.expectRevert(StrydeEscrow.NotContributor.selector);
        escrow.submitEvidence(TASK, EVIDENCE);

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.NotContributor.selector);
        escrow.submitEvidence(TASK, EVIDENCE);
    }

    function testEvidenceMustBeNonZero() public {
        _assigned();

        vm.prank(contributor);
        vm.expectRevert(StrydeEscrow.ZeroEvidenceHash.selector);
        escrow.submitEvidence(TASK, bytes32(0));
    }

    function testEvidenceIsAnchoredAndRecorded() public {
        _assigned();

        vm.expectEmit(true, true, true, true, address(escrow));
        emit EvidenceSubmitted(TASK, contributor, EVIDENCE);

        vm.prank(contributor);
        escrow.submitEvidence(TASK, EVIDENCE);

        (,,, bytes32 hash, uint8 status,,, uint64 evidenceAt) = escrow.getTask(TASK);

        assertEq(hash, EVIDENCE);
        assertEq(evidenceAt, uint64(block.timestamp));
        assertEq(status, uint8(StrydeEscrow.Status.EvidenceSubmitted));
    }

    function testEvidenceCanBeReplacedUntilSettlement() public {
        _withEvidence();

        bytes32 revised = keccak256("revision-2");
        vm.prank(contributor);
        escrow.submitEvidence(TASK, revised);

        (,,, bytes32 hash,,,,) = escrow.getTask(TASK);
        assertEq(hash, revised, "a revision replaces the commitment");
    }

    function testEvidenceCannotBeReplacedByAnyoneElse() public {
        _withEvidence();

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.NotContributor.selector);
        escrow.submitEvidence(TASK, keccak256("revision-2"));
    }

    function testSettlementNamesTheEvidenceItPaysFor() public {
        _withEvidence();

        vm.prank(funder);
        vm.expectRevert(
            abi.encodeWithSelector(
                StrydeEscrow.EvidenceMismatch.selector,
                EVIDENCE,
                keccak256("not-the-approved-revision")
            )
        );
        escrow.settle(TASK, keccak256("not-the-approved-revision"));
    }

    function testAReanchoredTaskIsPaidAgainstTheNamedEvidence() public {
        _withEvidence();

        bytes32 revised = keccak256("revision-2");
        vm.prank(contributor);
        escrow.submitEvidence(TASK, revised);

        // The stale hash is refused, the current one settles.
        vm.prank(funder);
        vm.expectRevert(
            abi.encodeWithSelector(StrydeEscrow.EvidenceMismatch.selector, revised, EVIDENCE)
        );
        escrow.settle(TASK, EVIDENCE);

        uint256 before = token.balanceOf(contributor);
        vm.prank(funder);
        escrow.settle(TASK, revised);

        assertEq(token.balanceOf(contributor), before + AMOUNT);
    }

    function testSettlementRequiresANamedEvidenceHash() public {
        _withEvidence();

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.ZeroEvidenceHash.selector);
        escrow.settle(TASK, bytes32(0));
    }

    function testOnlyTheFunderSettles() public {
        _withEvidence();

        vm.prank(contributor);
        vm.expectRevert(StrydeEscrow.NotFunder.selector);
        escrow.settle(TASK, EVIDENCE);

        vm.prank(stranger);
        vm.expectRevert(StrydeEscrow.NotFunder.selector);
        escrow.settle(TASK, EVIDENCE);
    }

    function testSettlementRequiresEvidence() public {
        _assigned();

        vm.prank(funder);
        vm.expectRevert(
            abi.encodeWithSelector(
                StrydeEscrow.InvalidState.selector,
                StrydeEscrow.Status.EvidenceSubmitted,
                StrydeEscrow.Status.Assigned
            )
        );
        escrow.settle(TASK, EVIDENCE);
    }

    function testSettlementPaysTheContributorExactlyOnce() public {
        _withEvidence();

        uint256 before = token.balanceOf(contributor);

        vm.expectEmit(true, true, false, true, address(escrow));
        emit TaskSettled(TASK, contributor, AMOUNT);

        vm.prank(funder);
        escrow.settle(TASK, EVIDENCE);

        assertEq(token.balanceOf(contributor), before + AMOUNT);
        assertEq(token.balanceOf(address(escrow)), 0);

        vm.prank(funder);
        vm.expectRevert(
            abi.encodeWithSelector(
                StrydeEscrow.InvalidState.selector,
                StrydeEscrow.Status.EvidenceSubmitted,
                StrydeEscrow.Status.Settled
            )
        );
        escrow.settle(TASK, EVIDENCE);
    }

    function testFunderCanRefundBeforeAssignment() public {
        _fund();

        uint256 before = token.balanceOf(funder);

        vm.expectEmit(true, true, false, true, address(escrow));
        emit TaskRefunded(TASK, funder, AMOUNT);

        vm.prank(funder);
        escrow.refund(TASK);

        assertEq(token.balanceOf(funder), before + AMOUNT);
        assertEq(token.balanceOf(address(escrow)), 0);
    }

    function testOnlyTheFunderRefunds() public {
        _fund();

        vm.prank(contributor);
        vm.expectRevert(StrydeEscrow.NotFunder.selector);
        escrow.refund(TASK);
    }

    function testRefundAfterAssignmentWaitsForTheDelay() public {
        _assigned();

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.RefundNotAvailable.selector);
        escrow.refund(TASK);

        vm.warp(block.timestamp + REFUND_DELAY);

        vm.prank(funder);
        escrow.refund(TASK);

        assertEq(token.balanceOf(address(escrow)), 0);
    }

    function testEvidenceBlocksRefundEvenAfterTheDelay() public {
        _withEvidence();

        vm.warp(block.timestamp + REFUND_DELAY);

        vm.prank(funder);
        vm.expectRevert(
            abi.encodeWithSelector(
                StrydeEscrow.InvalidState.selector,
                StrydeEscrow.Status.Funded,
                StrydeEscrow.Status.EvidenceSubmitted
            )
        );
        escrow.refund(TASK);
    }

    function testSettledTaskCannotBeRefunded() public {
        _withEvidence();

        vm.prank(funder);
        escrow.settle(TASK, EVIDENCE);

        vm.prank(funder);
        vm.expectRevert(
            abi.encodeWithSelector(
                StrydeEscrow.InvalidState.selector,
                StrydeEscrow.Status.Funded,
                StrydeEscrow.Status.Settled
            )
        );
        escrow.refund(TASK);
    }

    function testRefundedTaskCannotBeAssignedOrSettled() public {
        _fund();

        vm.prank(funder);
        escrow.refund(TASK);

        vm.prank(funder);
        vm.expectRevert(
            abi.encodeWithSelector(
                StrydeEscrow.InvalidState.selector,
                StrydeEscrow.Status.Funded,
                StrydeEscrow.Status.Refunded
            )
        );
        escrow.assignContributor(TASK, contributor);
    }

    function testAGrieferCannotTouchSomebodyElsesTask() public {
        _fund();

        vm.startPrank(stranger);
        vm.expectRevert(StrydeEscrow.NotFunder.selector);
        escrow.assignContributor(TASK, stranger);

        vm.expectRevert(StrydeEscrow.NotFunder.selector);
        escrow.refund(TASK);

        vm.expectRevert(StrydeEscrow.NotContributor.selector);
        escrow.submitEvidence(TASK, EVIDENCE);
        vm.stopPrank();
    }

    function testReentrantTokenCannotSettleTwice() public {
        ReentrantToken hostile = new ReentrantToken();
        StrydeEscrow guarded = new StrydeEscrow(hostile, REFUND_DELAY);

        hostile.mint(funder, AMOUNT);
        vm.prank(funder);
        hostile.approve(address(guarded), type(uint256).max);

        vm.prank(funder);
        guarded.fundTask(TASK, AMOUNT);
        vm.prank(funder);
        guarded.assignContributor(TASK, contributor);
        vm.prank(contributor);
        guarded.submitEvidence(TASK, EVIDENCE);

        hostile.arm(guarded, TASK, EVIDENCE);

        vm.prank(funder);
        vm.expectRevert(StrydeEscrow.TransferFailed.selector);
        guarded.settle(TASK, EVIDENCE);

        // The failed outer call rolled the state back, so the funds are intact
        // and the task is still awaiting settlement.
        assertEq(hostile.balanceOf(address(guarded)), AMOUNT);
        (,,,, uint8 status,,,) = guarded.getTask(TASK);
        assertEq(status, uint8(StrydeEscrow.Status.EvidenceSubmitted));
    }

    function testUnknownTaskReadsAsEmpty() public {
        (address funder_, address contributor_, uint256 amount_, bytes32 hash_, uint8 status_,,,) =
            escrow.getTask(bytes32(uint256(123)));

        assertEq(funder_, address(0));
        assertEq(contributor_, address(0));
        assertEq(amount_, 0);
        assertEq(hash_, bytes32(0));
        assertEq(status_, 0);
        assertFalse(escrow.taskExists(bytes32(uint256(123))));
    }

    function testConstructorRejectsAZeroToken() public {
        vm.expectRevert(StrydeEscrow.ZeroAddress.selector);
        new StrydeEscrow(IERC20(address(0)), REFUND_DELAY);
    }

    function testConstructorRejectsAZeroDelay() public {
        vm.expectRevert(StrydeEscrow.RefundNotAvailable.selector);
        new StrydeEscrow(token, 0);
    }
}
