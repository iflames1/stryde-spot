/**
 * The parts of StrydeEscrow the interface calls.
 *
 * `as const` is what lets viem infer the argument and return types, so a wrong
 * argument is a type error at the call site rather than a reverted transaction.
 */
export const strydeEscrowAbi = [
    {
        type: "function",
        name: "fundTask",
        stateMutability: "nonpayable",
        inputs: [
            { name: "taskId", type: "bytes32" },
            { name: "amountPerSlot", type: "uint256" },
            { name: "slots", type: "uint32" },
            { name: "operatorMayPay", type: "bool" },
        ],
        outputs: [],
    },
    {
        type: "function",
        name: "paySlot",
        stateMutability: "nonpayable",
        inputs: [
            { name: "taskId", type: "bytes32" },
            { name: "slotIndex", type: "uint32" },
            { name: "contributor", type: "address" },
            { name: "evidenceHash", type: "bytes32" },
        ],
        outputs: [],
    },
    {
        type: "function",
        name: "refundTask",
        stateMutability: "nonpayable",
        inputs: [{ name: "taskId", type: "bytes32" }],
        outputs: [],
    },
    {
        type: "function",
        name: "getTask",
        stateMutability: "view",
        inputs: [{ name: "taskId", type: "bytes32" }],
        outputs: [
            { name: "funder", type: "address" },
            { name: "amountPerSlot", type: "uint256" },
            { name: "slots", type: "uint32" },
            { name: "paidSlots", type: "uint32" },
            { name: "operatorMayPay", type: "bool" },
            { name: "status", type: "uint8" },
            { name: "fundedAt", type: "uint64" },
        ],
    },
] as const

/** The contract's status enum, for an independent client-side comparison. */
export const ESCROW_STATUS = {
    0: "none",
    1: "funded",
    2: "settled",
    3: "refunded",
} as const
