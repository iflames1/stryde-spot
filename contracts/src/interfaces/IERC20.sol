// SPDX-License-Identifier: MIT
pragma solidity 0.8.28;

/// @notice The subset of ERC-20 the escrow needs.
/// @dev Deliberately minimal: the escrow never mints, burns or approves.
interface IERC20 {
    function balanceOf(address account) external view returns (uint256);

    function transfer(address to, uint256 amount) external returns (bool);

    function transferFrom(address from, address to, uint256 amount) external returns (bool);
}
