// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

import {IERC20} from "./interfaces/IERC20.sol";

/// @title StrydeEscrow
/// @notice Conditional, multi-slot payment for a StrydeSpot task, denominated in
/// one ERC-20 token.
///
/// A task is funded once for `slots` places at `amountPerSlot` each. Every place
/// is paid independently, and paying a place is the same action as anchoring the
/// evidence that won it: there is no state in which money is committed to work
/// nobody approved.
///
///     None ──fund──► Funded ──paySlot (× slots)──► Settled
///                       └──────── refundTask ─────► Refunded
///
/// The funder may pay every slot. An `operator` may also pay, but only for a
/// task that opted in at funding time (`operatorMayPay`), and only the fixed
/// amount, once per slot, to the address it names. That is the smallest power
/// an automated reviewer needs: it can release money for a task the funder
/// already agreed could settle automatically, and nothing else. The operator can
/// never refund, never change an amount, and never exceed the slot count.
///
/// There is no owner, no upgrade path and no rescue function. The token and the
/// operator are fixed at deployment.
contract StrydeEscrow {
    /// @notice The most places a single task may fund. A guard against a typo
    /// multiplying an amount into a number nobody meant to lock.
    uint32 public constant MAX_SLOTS = 32;

    enum Status {
        None,
        Funded,
        Settled,
        Refunded
    }

    struct Task {
        address funder;
        uint256 amountPerSlot;
        uint32 slots;
        uint32 paidSlots;
        bool operatorMayPay;
        Status status;
        uint64 fundedAt;
    }

    struct Slot {
        address contributor;
        bytes32 evidenceHash;
        uint64 paidAt;
    }

    /// @notice The token every task is denominated in.
    IERC20 public immutable token;

    /// @notice The address that may pay an opted-in task automatically. It has
    /// no other authority.
    address public immutable operator;

    mapping(bytes32 => Task) private _tasks;
    mapping(bytes32 => mapping(uint32 => Slot)) private _slots;

    uint256 private _entered;

    error ZeroAddress();
    error ZeroAmount();
    error InvalidTask();
    error InvalidSlotCount();
    error TaskAlreadyExists();
    error UnknownTask();
    error TaskNotFunded();
    error SlotOutOfRange();
    error SlotAlreadyPaid();
    error ZeroEvidenceHash();
    error ContributorCannotBeFunder();
    error NotFunder();
    error NotAuthorizedPayer();
    error RefundAvailable();
    error TransferFailed();
    error Reentrancy();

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

    modifier nonReentrant() {
        if (_entered != 0) revert Reentrancy();
        _entered = 1;
        _;
        _entered = 0;
    }

    constructor(IERC20 token_, address operator_) {
        if (address(token_) == address(0)) revert ZeroAddress();
        if (operator_ == address(0)) revert ZeroAddress();

        token = token_;
        operator = operator_;
    }

    /// @notice Lock `amountPerSlot * slots` of the token against `taskId`.
    /// @dev The funder is recorded as the caller. A task id can be funded once.
    /// `operatorMayPay` decides, permanently, whether the operator may release
    /// this task's money without the funder present.
    function fundTask(bytes32 taskId, uint256 amountPerSlot, uint32 slots, bool operatorMayPay)
        external
        nonReentrant
    {
        if (taskId == bytes32(0)) revert InvalidTask();
        if (amountPerSlot == 0) revert ZeroAmount();
        if (slots == 0 || slots > MAX_SLOTS) revert InvalidSlotCount();
        if (_tasks[taskId].status != Status.None) revert TaskAlreadyExists();

        uint256 total = amountPerSlot * slots;

        uint256 before = token.balanceOf(address(this));
        _safeTransferFrom(msg.sender, address(this), total);
        uint256 received = token.balanceOf(address(this)) - before;
        // A fee-on-transfer token would leave the task under-collateralised.
        if (received != total) revert TransferFailed();

        _tasks[taskId] = Task({
            funder: msg.sender,
            amountPerSlot: amountPerSlot,
            slots: slots,
            paidSlots: 0,
            operatorMayPay: operatorMayPay,
            status: Status.Funded,
            // casting to 'uint64' is safe: Unix timestamps fit for ~584 billion years
            // forge-lint: disable-next-line(unsafe-typecast)
            fundedAt: uint64(block.timestamp)
        });

        // The effect is already recorded, and the guard prevents re-entry.
        // forge-lint: disable-next-line(reentrancy-events)
        emit TaskFunded(taskId, msg.sender, amountPerSlot, slots, operatorMayPay);
    }

    /// @notice Pay one place, anchoring the evidence it is paid for.
    ///
    /// The funder may pay any place. The operator may pay only when the task
    /// opted in, and receives no other privilege. The evidence hash is opaque
    /// here; StrydeSpot checks that it matches the submission it approved.
    function paySlot(bytes32 taskId, uint32 slotIndex, address contributor, bytes32 evidenceHash)
        external
        nonReentrant
    {
        Task storage task = _task(taskId);

        if (task.status != Status.Funded) revert TaskNotFunded();

        if (msg.sender != task.funder) {
            if (msg.sender != operator || !task.operatorMayPay) revert NotAuthorizedPayer();
        }

        if (slotIndex >= task.slots) revert SlotOutOfRange();
        if (_slots[taskId][slotIndex].paidAt != 0) revert SlotAlreadyPaid();
        if (contributor == address(0)) revert ZeroAddress();
        if (contributor == task.funder) revert ContributorCannotBeFunder();
        if (evidenceHash == bytes32(0)) revert ZeroEvidenceHash();

        // State is written before the transfer, and the function is
        // non-reentrant, so a hostile token cannot be paid twice.
        // casting to 'uint64' is safe: see `fundedAt`
        // forge-lint: disable-next-line(unsafe-typecast)
        _slots[taskId][slotIndex] = Slot({
            contributor: contributor, evidenceHash: evidenceHash, paidAt: uint64(block.timestamp)
        });

        task.paidSlots += 1;
        if (task.paidSlots == task.slots) {
            task.status = Status.Settled;
        }

        uint256 amount = task.amountPerSlot;

        emit SlotPaid(taskId, slotIndex, contributor, evidenceHash, amount);

        _safeTransfer(contributor, amount);
    }

    /// @notice Return the money for every unpaid place to the funder.
    ///
    /// Allowed only while the task is still `Funded` and nothing has been paid.
    /// A partially delivered task is a task in progress: StrydeSpot refuses
    /// cancellation while work is awaiting a decision, and the contract refuses
    /// it once a place has been settled.
    function refundTask(bytes32 taskId) external nonReentrant {
        Task storage task = _task(taskId);

        if (msg.sender != task.funder) revert NotFunder();
        if (task.status != Status.Funded) revert RefundAvailable();
        if (task.paidSlots != 0) revert RefundAvailable();

        uint256 amount = task.amountPerSlot * (task.slots - task.paidSlots);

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
            uint256 amountPerSlot,
            uint32 slots,
            uint32 paidSlots,
            bool operatorMayPay,
            uint8 status,
            uint64 fundedAt
        )
    {
        Task storage task = _tasks[taskId];

        return (
            task.funder,
            task.amountPerSlot,
            task.slots,
            task.paidSlots,
            task.operatorMayPay,
            uint8(task.status),
            task.fundedAt
        );
    }

    /// @notice Read one place. Zeroed until it is paid.
    function getSlot(bytes32 taskId, uint32 slotIndex)
        external
        view
        returns (address contributor, bytes32 evidenceHash, uint64 paidAt)
    {
        Slot storage paid = _slots[taskId][slotIndex];

        return (paid.contributor, paid.evidenceHash, paid.paidAt);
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
