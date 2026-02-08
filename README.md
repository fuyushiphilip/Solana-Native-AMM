# Solana Constant-Product AMM (Anchor)

This project implements a constant‑product AMM (`x * y = k`) on Solana using Rust + Anchor. It is **inspired by Uniswap v2/v3** but is fully native to Solana’s accounts model, PDA authority patterns, and CPI‑based token flows.

## Why Solana is Different (and how this program reflects that)
- **Accounts model vs. EVM storage**: All state lives in explicit accounts. The pool is a PDA derived from the two token mints (sorted), and vaults + LP mint are PDA‑owned so the program, not an EOA, controls liquidity.
- **No gas metering; compute units & parallelism**: State transitions are deterministic and linear. There is no reentrancy guard because Solana enforces account locks per transaction. The program still validates accounts and invariants after CPIs to mitigate malicious callback behavior.
- **Token handling via SPL Token CPI**: All mint, burn, transfer, approve, and revoke operations are CPIs to the SPL Token program. No internal token ledger exists.
- **Fixed‑point arithmetic**: Uses `u128` intermediates for precise math, avoiding floating‑point errors in price impact and fee calculations.

## Key Design Points
- **Pool PDA**: `PDA("pool", mint_a, mint_b)` with enforced mint ordering for uniqueness.
- **Vaults**: `PDA("vault", pool, mint)` token accounts, owned by the pool PDA.
- **LP mint**: `PDA("lp_mint", pool)` owned by the pool PDA, with mint authority = pool.
- **Instructions**:
  - `initialize_pool`
  - `add_liquidity` (delegated transfer via approve -> transfer -> revoke)
  - `remove_liquidity`
  - `swap` (slippage‑bounded, fee‑aware constant‑product)
- **Fee model**: Fee in bps (default test uses 30 = 0.30%).

## Files
- Program: `programs/amm/src/lib.rs`
- Tests: `tests/amm.ts`
- Deployment: `Anchor.toml`, `migrations/deploy.ts`

## Build & Test
1. Ensure Anchor + Solana CLI are installed.
2. Update the program ID (if needed):
   - `anchor keys list`
   - Replace the ID in `programs/amm/src/lib.rs` and `Anchor.toml`
3. Run tests:
   - `anchor test`

## Implementation Notes
- **Reentrancy**: Solana’s runtime locks accounts for the duration of a transaction, preventing EVM‑style reentrancy. However, CPIs can call arbitrary programs; we validate all accounts and re‑assert invariants (like `k` non‑decreasing) after CPIs.
- **Slippage**: Swaps require `min_amount_out`. Add/remove liquidity also enforce minimums.
- **Reserve syncing**: Reserves are synced to vault balances after CPIs to prevent drift.

## Resume‑Friendly Summary
Implemented a constant‑product AMM on Solana using Rust, featuring PDA‑based vault authorities, CPI‑based token transfers and LP minting, and deterministic pool state transitions optimized for parallel execution.
