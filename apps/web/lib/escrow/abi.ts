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
            { name: "amount", type: "uint256" },
        ],
        outputs: [],
    },
    {
        type: "function",
        name: "assignContributor",
        stateMutability: "nonpayable",
        inputs: [
            { name: "taskId", type: "bytes32" },
            { name: "contributor", type: "address" },
        ],
        outputs: [],
    },
    {
        type: "function",
        name: "submitEvidence",
        stateMutability: "nonpayable",
        inputs: [
            { name: "taskId", type: "bytes32" },
            { name: "evidenceHash", type: "bytes32" },
        ],
        outputs: [],
    },
    {
        type: "function",
        name: "settle",
        stateMutability: "nonpayable",
        inputs: [
            { name: "taskId", type: "bytes32" },
            { name: "expectedEvidenceHash", type: "bytes32" },
        ],
        outputs: [],
    },
    {
        type: "function",
        name: "refund",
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
            { name: "contributor", type: "address" },
            { name: "amount", type: "uint256" },
            { name: "evidenceHash", type: "bytes32" },
            { name: "status", type: "uint8" },
            { name: "fundedAt", type: "uint64" },
            { name: "assignedAt", type: "uint64" },
            { name: "evidenceAt", type: "uint64" },
        ],
    },
] as const

/** The contract's status enum, for an independent client-side comparison. */
export const ESCROW_STATUS = {
    0: "none",
    1: "funded",
    2: "assigned",
    3: "evidence_submitted",
    4: "settled",
    5: "refunded",
} as const
