// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {IERC20} from "./interfaces/IERC20.sol";

/// @title StrydeEscrow
/// @notice Conditional payment for a StrydeSpot task, denominated in one ERC-20 token.
///
/// A task moves through one explicit state machine:
///
///     None ──fund──► Funded ──assign──► Assigned ──evidence──► EvidenceSubmitted
///                       │                    │                          │
///                       │                    └──── refund (after delay) ─┤
///                       └────────────── refund ─────────────────────────┤
///                                                                        │
///                                            settle (funder only) ◄─────┘
///
/// The organization that funds a task is the only party that may assign a
/// contributor, settle it, or refund it. The contributor is the only party that
/// may anchor evidence. Funds leave the contract exactly once: either to the
/// contributor on settlement, or back to the funder on refund.
///
/// There is no owner, no upgrade path and no rescue function. The token and the
/// refund delay are fixed at deployment, so the terms cannot change after money
/// is locked.
contract StrydeEscrow {
    enum Status {
        None,
        Funded,
        Assigned,
        EvidenceSubmitted,
        Settled,
        Refunded
    }

    struct Task {
        address funder;
        address contributor;
        uint256 amount;
        bytes32 evidenceHash;
        uint64 fundedAt;
        uint64 assignedAt;
        uint64 evidenceAt;
        Status status;
    }

    /// @notice The token every task is denominated in.
    IERC20 public immutable token;

    /// @notice How long a funder must wait before reclaiming an assigned task
    /// that has no evidence. Prevents an unresponsive contributor from locking
    /// funds forever without introducing a dispute system.
    uint64 public immutable refundDelay;

    mapping(bytes32 => Task) private _tasks;

    uint256 private _entered;

    error ZeroAddress();
    error ZeroAmount();
    error InvalidTask();
    error TaskAlreadyExists();
    error UnknownTask();
    error InvalidState(Status expected, Status actual);
    error NotFunder();
    error NotContributor();
    error ZeroEvidenceHash();
    error EvidenceMismatch(bytes32 anchored, bytes32 expected);
    error ContributorCannotBeFunder();
    error RefundNotAvailable();
    error TransferFailed();
    error Reentrancy();

    event TaskFunded(bytes32 indexed taskId, address indexed funder, uint256 amount);
    event ContributorAssigned(bytes32 indexed taskId, address indexed contributor);
    event EvidenceSubmitted(
        bytes32 indexed taskId, address indexed contributor, bytes32 indexed evidenceHash
    );
    event TaskSettled(bytes32 indexed taskId, address indexed contributor, uint256 amount);
    event TaskRefunded(bytes32 indexed taskId, address indexed funder, uint256 amount);

    modifier nonReentrant() {
        if (_entered != 0) revert Reentrancy();
        _entered = 1;
        _;
        _entered = 0;
    }

    constructor(IERC20 token_, uint64 refundDelay_) {
        if (address(token_) == address(0)) revert ZeroAddress();
        if (refundDelay_ == 0) revert RefundNotAvailable();

        token = token_;
        refundDelay = refundDelay_;
    }

    /// @notice Lock `amount` of the token against `taskId`.
    /// @dev The funder is recorded as the caller. A task id can be funded once.
    function fundTask(bytes32 taskId, uint256 amount) external nonReentrant {
        if (taskId == bytes32(0)) revert InvalidTask();
        if (amount == 0) revert ZeroAmount();
        if (_tasks[taskId].status != Status.None) revert TaskAlreadyExists();

        uint256 before = token.balanceOf(address(this));
        _safeTransferFrom(msg.sender, address(this), amount);
        uint256 received = token.balanceOf(address(this)) - before;
        // A fee-on-transfer token would leave the task under-collateralised.
        if (received != amount) revert TransferFailed();

        _tasks[taskId] = Task({
            funder: msg.sender,
            contributor: address(0),
            amount: amount,
            evidenceHash: bytes32(0),
            // casting to 'uint64' is safe: Unix timestamps fit for ~584 billion years
            // forge-lint: disable-next-line(unsafe-typecast)
            fundedAt: uint64(block.timestamp),
            assignedAt: 0,
            evidenceAt: 0,
            status: Status.Funded
        });

        // The effect is already recorded, and the guard prevents re-entry.
        // forge-lint: disable-next-line(reentrancy-events)
        emit TaskFunded(taskId, msg.sender, amount);
    }

    /// @notice Name the contributor who will be paid on settlement.
    /// @dev Only the funder may choose the contributor, and only while no
    /// evidence has been anchored.
    function assignContributor(bytes32 taskId, address contributor) external {
        Task storage task = _task(taskId);

        if (msg.sender != task.funder) revert NotFunder();
        if (task.status != Status.Funded) revert InvalidState(Status.Funded, task.status);
        if (contributor == address(0)) revert ZeroAddress();
        if (contributor == task.funder) revert ContributorCannotBeFunder();

        task.contributor = contributor;
        // casting to 'uint64' is safe: Unix timestamps fit for ~584 billion years
        // forge-lint: disable-next-line(unsafe-typecast)
        task.assignedAt = uint64(block.timestamp);
        task.status = Status.Assigned;

        emit ContributorAssigned(taskId, contributor);
    }

    /// @notice Anchor the hash of the delivered evidence.
    /// @dev Only the assigned contributor may call this. The hash is opaque to
    /// the contract; StrydeSpot verifies that it matches the submission the
    /// contributor made in the application.
    function submitEvidence(bytes32 taskId, bytes32 evidenceHash) external {
        Task storage task = _task(taskId);

        if (msg.sender != task.contributor) revert NotContributor();
        if (evidenceHash == bytes32(0)) revert ZeroEvidenceHash();

        // Re-anchoring is allowed while the task is unsettled. A review that asks
        // for changes produces a new revision, and the commitment has to follow
        // it; freezing the first hash would either pay for abandoned work or
        // strand the funds.
        if (task.status != Status.Assigned && task.status != Status.EvidenceSubmitted) {
            revert InvalidState(Status.Assigned, task.status);
        }

        task.evidenceHash = evidenceHash;
        // casting to 'uint64' is safe: Unix timestamps fit for ~584 billion years
        // forge-lint: disable-next-line(unsafe-typecast)
        task.evidenceAt = uint64(block.timestamp);
        task.status = Status.EvidenceSubmitted;

        emit EvidenceSubmitted(taskId, msg.sender, evidenceHash);
    }

    /// @notice Approve the work and pay the contributor.
    /// @dev Requires anchored evidence, so approval cannot be a transaction that
    /// merely claims work was done. State is written before the transfer and the
    /// function is non-reentrant, so a hostile token cannot settle twice.
    function settle(bytes32 taskId, bytes32 expectedEvidenceHash) external nonReentrant {
        Task storage task = _task(taskId);

        if (msg.sender != task.funder) revert NotFunder();
        if (task.status != Status.EvidenceSubmitted) {
            revert InvalidState(Status.EvidenceSubmitted, task.status);
        }
        if (expectedEvidenceHash == bytes32(0)) revert ZeroEvidenceHash();

        // The payer names the evidence being paid for. If the contributor
        // re-anchored in between — for a revision the funder did not approve —
        // this reverts rather than quietly paying against a different record.
        if (task.evidenceHash != expectedEvidenceHash) {
            revert EvidenceMismatch(task.evidenceHash, expectedEvidenceHash);
        }

        address contributor = task.contributor;
        uint256 amount = task.amount;

        task.status = Status.Settled;

        emit TaskSettled(taskId, contributor, amount);

        _safeTransfer(contributor, amount);
    }

    /// @notice Return the locked funds to the funder.
    ///
    /// Allowed while no contributor is assigned, or after `refundDelay` has
    /// elapsed since assignment with no evidence. Once evidence exists, the
    /// only paths are settlement or an off-chain resolution; the contract will
    /// not let the funder withdraw from under delivered work.
    function refund(bytes32 taskId) external nonReentrant {
        Task storage task = _task(taskId);

        if (msg.sender != task.funder) revert NotFunder();

        if (task.status == Status.Assigned) {
            // A validator can move the timestamp by seconds; the delay is days.
            // forge-lint: disable-next-line(block-timestamp)
            if (block.timestamp < uint256(task.assignedAt) + uint256(refundDelay)) {
                revert RefundNotAvailable();
            }
        } else if (task.status != Status.Funded) {
            revert InvalidState(Status.Funded, task.status);
        }

        uint256 amount = task.amount;
        task.status = Status.Refunded;

        emit TaskRefunded(taskId, task.funder, amount);

        _safeTransfer(task.funder, amount);
    }

    /// @notice Read a task. Returns zeroed fields for an unknown id.
    function getTask(bytes32 taskId)
        external
        view
        returns (
            address funder,
            address contributor,
            uint256 amount,
            bytes32 evidenceHash,
            uint8 status,
            uint64 fundedAt,
            uint64 assignedAt,
            uint64 evidenceAt
        )
    {
        Task storage task = _tasks[taskId];

        return (
            task.funder,
            task.contributor,
            task.amount,
            task.evidenceHash,
            uint8(task.status),
            task.fundedAt,
            task.assignedAt,
            task.evidenceAt
        );
    }

    /// @notice Whether a task id has ever been funded.
    function taskExists(bytes32 taskId) external view returns (bool) {
        return _tasks[taskId].status != Status.None;
    }

    function _task(bytes32 taskId) private view returns (Task storage task) {
        task = _tasks[taskId];
        if (task.status == Status.None) revert UnknownTask();
    }

    /// @dev ERC-20 tokens are inconsistent about returning a boolean. Accept
    /// both a `true` return and no return data, and reject an explicit `false`.
    function _safeTransfer(address to, uint256 amount) private {
        // The caller holds the nonReentrant guard; this lint cannot see across
        // functions.
        bytes memory payload = abi.encodeCall(IERC20.transfer, (to, amount));
        // forge-lint: disable-next-line(reentrancy-no-eth)
        (bool ok, bytes memory data) = address(token).call(payload);

        if (!ok || (data.length != 0 && !abi.decode(data, (bool)))) revert TransferFailed();
    }

    function _safeTransferFrom(address from, address to, uint256 amount) private {
        bytes memory payload = abi.encodeCall(IERC20.transferFrom, (from, to, amount));
        // forge-lint: disable-next-line(reentrancy-no-eth)
        (bool ok, bytes memory data) = address(token).call(payload);

        if (!ok || (data.length != 0 && !abi.decode(data, (bool)))) revert TransferFailed();
    }
}
