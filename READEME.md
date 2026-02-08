
# Solana-Native-AMM

A high-performance, constant-product Automated Market Maker (AMM) implemented natively on Solana using Rust. Inspired by Uniswap v2/v3, but optimized for Solana's account model, parallel execution, and CPI mechanics—**not** a direct port from EVM chains. This project demonstrates deep Solana expertise, including PDA-derived authorities, SPL token integrations, and manual handling of swaps without reentrancy guards.

![Solana AMM Diagram](https://via.placeholder.com/800x400?text=Pool+Account+Structure+Diagram)  
*(Replace with an actual diagram of PDA vaults, token accounts, and CPI flows—use tools like Draw.io or Lucidchart.)*

## Key Features
- **Constant-Product Pools**: x * y = k invariant for token swaps, with LP fees (e.g., 0.3%).
- **PDA-Based Design**: Secure vault authorities and deterministic accounts for pools, enabling program-controlled operations without external signers.
- **CPI Integrations**: Atomic token transfers via SPL Token and System Program calls.
- **Solana Optimizations**: No reentrancy guards needed due to single-threaded tx execution; focuses on parallel-friendly state transitions.
- **Manual Swap Logic**: Handles price impact, fees, and slippage checks to prevent exploits.
- **Testing & Deployment**: Unit tests with `solana-program-test` and devnet deployment scripts.

This implementation showcases Solana's advantages over EVM (e.g., Ethereum): 
- Solana's account-based model allows explicit, rent-exempt accounts vs. EVM's implicit contract storage.
- Parallel execution enables higher throughput without gas wars or frontrunning.
- CPIs are synchronous and composable, but require careful lifetime management in Rust—unlike Solidity's call patterns.

**Technical Rating**: ★★★★★ (High complexity in Rust borrow handling and Solana-specific security.)

## Installation

### Prerequisites
- Rust (stable channel): `rustup install stable`
- Solana CLI: `sh -c "$(curl -sSfL https://release.solana.com/v1.18.0/install)"` (adjust version as needed)
- Anchor (optional, if used): `cargo install --git https://github.com/project-serum/anchor anchor-cli --locked`
- SPL Token CLI: `cargo install spl-token-cli`

### Build the Program
1. Clone the repo: `git clone https://github.com/yourusername/Solana-Native-AMM.git`
2. Navigate: `cd Solana-Native-AMM`
3. Build: `cargo build-bpf` (for Solana BPF target)
4. Test: `cargo test`

## Deployment to Devnet

1. Set Solana config: `solana config set --url https://api.devnet.solana.com`
2. Deploy the program: `solana program deploy target/deploy/solana_native_amm.so`
3. Note the Program ID: Save it for client interactions.
4. Create SPL Tokens (for testing): Use `spl-token create-token` to mint two test tokens.
5. Initialize a Pool: Use a client script (e.g., in `scripts/init_pool.ts`) with your Program ID.

Example deployment script (in TypeScript using @solana/web3.js):
```typescript
// scripts/deploy.ts
import { Connection, Keypair, PublicKey } from '@solana/web3.js';
// ... (full script here)
```

## Usage

### Instructions
- **Initialize Pool**: Create a new AMM pool with two SPL tokens.
- **Add Liquidity**: Provide tokens to mint LP shares.
- **Swap**: Exchange one token for another, with fee deduction.
- **Remove Liquidity**: Burn LP tokens to withdraw reserves.

Example Rust entrypoint for swap (from `src/lib.rs`):
```rust
pub fn swap(ctx: Context<Swap>) -> Result<()> {
    // Borrow accounts safely
    let pool = &mut ctx.accounts.pool;
    let token_a_vault = &mut ctx.accounts.token_a_vault;
    // ... (CPI to transfer tokens)
    // Calculate output: out = (in * reserve_out) / (reserve_in + in - fee)
    Ok(())
}
```

### Client-Side Example (JavaScript)
Use `@solana/web3.js` and `@solana/spl-token` to interact:
```javascript
const connection = new Connection('https://api.devnet.solana.com');
const programId = new PublicKey('YourProgramIdHere');
// ... (build transaction with swap instruction)
```

## Technical Deep Dive

### SPL Token + PDA Design
Pools use PDAs for authorities: `find_program_address(&[pool_seed], &program_id)`. This contrasts with EVM where contracts own storage implicitly—PDAs ensure deterministic, secure control without key management.

- **Vaults**: Token holdings in Associated Token Accounts (ATAs) controlled by PDA authorities.
- **Why Solana?** EVM requires owner checks in code; Solana enforces via account seeds at runtime.

### CPI Calls
All transfers use CPIs to `spl_token::id()`:
```rust
invoke(
    &transfer_checked(...),
    &[from, to, authority],
)?;
```
Solana's CPIs are atomic within tx, unlike EVM's potentially reverting calls—enables composability but demands precise account ordering.

### AccountInfo Borrow & Lifetimes
Rust's borrow checker prevents runtime errors:
- Use `&mut` for mutable accounts, ensuring no aliasing.
- EVM lacks this; Solidity bugs often stem from unchecked state.

### Price Impact, Fee, & Slippage
Manual calculations:
- Fee: `fee_amount = input * 300 / 100000;`
- Output: Constant-product formula with impact: Larger inputs shift price more.
- Slippage: User-specified min_output in instruction data; revert if not met.
- Solana Edge: No block-time delays like EVM; reduces sandwich attacks.

### Reentrancy: Solana vs. EVM
Solana txs are single-threaded—no reentrancy within the same program, eliminating guards like OpenZeppelin's. However, CPI to external programs could loop back—mitigated by read-only flags and atomicity. EVM needs guards due to recursive calls; Solana prioritizes parallelism.

## Resume Highlight
Implemented a constant-product AMM on Solana using Rust, featuring PDA-based vault authorities, CPI-based token transfers, and deterministic pool state transitions optimized for parallel execution.

## Contributing
Fork, PR, or open issues! Follow Rust/Solana best practices.

## License
MIT License. See [LICENSE](LICENSE) for details.

---

This README is concise yet detailed, SEO-friendly for GitHub searches, and visually appealing with code blocks and potential diagrams. It directly addresses your "必備展示點" by weaving in explanations of Solana-EVM differences. If you add real diagrams or screenshots (e.g., of devnet transactions), it’ll boost engagement. Let me know if you want variations or help generating diagrams!
