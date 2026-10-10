import type { NextConfig } from "next"

/**
 * The Base Account connector pulls in Coinbase's x402 payment SDK, whose own
 * packages are optional peers that are not installed. StrydeSpot does not enable
 * Base Account, so it is aliased away. See
 * `lib/wallet/optional-payment-modules.ts`.
 */
const stub = "./lib/wallet/optional-payment-modules.ts"

const nextConfig: NextConfig = {
    turbopack: {
        resolveAlias: { "@base-org/account": stub },
    },
    webpack: (config) => {
        config.resolve.alias = {
            ...config.resolve.alias,
            "@base-org/account": false,
        }

        return config
    },
}

export default nextConfig
