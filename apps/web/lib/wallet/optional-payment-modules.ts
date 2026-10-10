/**
 * Stand-in for the Base Account wallet connector.
 *
 * `@wagmi/connectors` re-exports a connector that loads `@base-org/account`,
 * which in turn statically pulls in Coinbase's x402 payment SDK. That SDK
 * declares its `@x402/*` packages as optional peers, so they are not installed
 * here, and the dynamic import that should have kept them out is reached
 * through a static import chain that the bundler still follows. The result is a
 * build that fails on modules which would never run.
 *
 * StrydeSpot does not enable Base Account, so this alias replaces the whole
 * subtree with the single function that connector destructures. If the
 * connector is ever constructed it fails the same way a missing optional peer
 * would, which is the behaviour the connector already handles.
 */
export function createBaseAccountSDK(): never {
    throw new Error("Base Account is not enabled.")
}
