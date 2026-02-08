use anchor_lang::prelude::*;
use anchor_spl::associated_token::AssociatedToken;
use anchor_spl::token::{
    self, Approve, Burn, Mint, MintTo, Revoke, Token, TokenAccount, Transfer,
};

// NOTE: Update this ID after running `anchor keys list` / `anchor keys sync`.
declare_id!("Fg6PaFpoGXkYsidMpWxTWqk5AW8nH5vWQ8u9sA4qB6p");

const FEE_BPS_DENOMINATOR: u128 = 10_000;

#[program]
pub mod amm {
    use super::*;

    pub fn initialize_pool(ctx: Context<InitializePool>, fee_bps: u16) -> Result<()> {
        // Enforce deterministic ordering to avoid duplicate pools for the same pair.
        require!(
            ctx.accounts.mint_a.key() < ctx.accounts.mint_b.key(),
            AmmError::InvalidMintOrder
        );
        require!(fee_bps < FEE_BPS_DENOMINATOR as u16, AmmError::InvalidFee);

        let pool = &mut ctx.accounts.pool;
        pool.token_a_mint = ctx.accounts.mint_a.key();
        pool.token_b_mint = ctx.accounts.mint_b.key();
        pool.vault_a = ctx.accounts.vault_a.key();
        pool.vault_b = ctx.accounts.vault_b.key();
        pool.lp_mint = ctx.accounts.lp_mint.key();
        pool.bump = *ctx.bumps.get("pool").ok_or(AmmError::MissingBump)?;
        pool.lp_bump = *ctx.bumps.get("lp_mint").ok_or(AmmError::MissingBump)?;
        pool.vault_a_bump = *ctx.bumps.get("vault_a").ok_or(AmmError::MissingBump)?;
        pool.vault_b_bump = *ctx.bumps.get("vault_b").ok_or(AmmError::MissingBump)?;
        pool.fee_bps = fee_bps;
        pool.reserve_a = 0;
        pool.reserve_b = 0;

        Ok(())
    }

    pub fn add_liquidity(
        ctx: Context<AddLiquidity>,
        amount_a_desired: u64,
        amount_b_desired: u64,
        min_lp: u64,
    ) -> Result<()> {
        require!(amount_a_desired > 0 && amount_b_desired > 0, AmmError::ZeroAmount);

        let pool = &mut ctx.accounts.pool;
        let reserve_a = pool.reserve_a as u128;
        let reserve_b = pool.reserve_b as u128;

        let (amount_a, amount_b, lp_to_mint) = if reserve_a == 0 && reserve_b == 0 {
            let liquidity = integer_sqrt(
                (amount_a_desired as u128)
                    .checked_mul(amount_b_desired as u128)
                    .ok_or(AmmError::MathOverflow)?,
            ) as u64;
            require!(liquidity > 0, AmmError::ZeroAmount);
            (amount_a_desired, amount_b_desired, liquidity)
        } else {
            require!(reserve_a > 0 && reserve_b > 0, AmmError::InsufficientLiquidity);
            let amount_b_opt = quote(amount_a_desired, reserve_a, reserve_b)?;
            let (amount_a, amount_b) = if amount_b_opt <= amount_b_desired {
                (amount_a_desired, amount_b_opt)
            } else {
                let amount_a_opt = quote(amount_b_desired, reserve_b, reserve_a)?;
                (amount_a_opt, amount_b_desired)
            };

            let total_lp = ctx.accounts.lp_mint.supply as u128;
            require!(total_lp > 0, AmmError::InsufficientLiquidity);

            let lp_from_a = (amount_a as u128)
                .checked_mul(total_lp)
                .ok_or(AmmError::MathOverflow)?
                .checked_div(reserve_a)
                .ok_or(AmmError::MathOverflow)?;
            let lp_from_b = (amount_b as u128)
                .checked_mul(total_lp)
                .ok_or(AmmError::MathOverflow)?
                .checked_div(reserve_b)
                .ok_or(AmmError::MathOverflow)?;
            let lp_to_mint = lp_from_a.min(lp_from_b) as u64;
            (amount_a, amount_b, lp_to_mint)
        };

        require!(amount_a > 0 && amount_b > 0, AmmError::ZeroAmount);
        require!(lp_to_mint > 0, AmmError::ZeroAmount);
        require!(lp_to_mint >= min_lp, AmmError::SlippageExceeded);

        // Solana locks all accounts in the transaction and executes instructions atomically.
        // That eliminates traditional EVM-style reentrancy. Still, CPIs can invoke arbitrary
        // programs, so we validate all accounts and enforce invariants after CPIs.

        let pool_bump = [pool.bump];
        let signer_seeds: [&[u8]; 4] = [
            b"pool",
            pool.token_a_mint.as_ref(),
            pool.token_b_mint.as_ref(),
            pool_bump.as_ref(),
        ];
        let signer = &[&signer_seeds[..]];

        // Demonstrate delegated transfers: user approves the pool PDA, pool transfers, then revoke.
        token::approve(
            CpiContext::new(
                ctx.accounts.token_program.to_account_info(),
                Approve {
                    to: ctx.accounts.user_ata_a.to_account_info(),
                    delegate: pool.to_account_info(),
                    authority: ctx.accounts.user.to_account_info(),
                },
            ),
            amount_a,
        )?;
        token::approve(
            CpiContext::new(
                ctx.accounts.token_program.to_account_info(),
                Approve {
                    to: ctx.accounts.user_ata_b.to_account_info(),
                    delegate: pool.to_account_info(),
                    authority: ctx.accounts.user.to_account_info(),
                },
            ),
            amount_b,
        )?;

        token::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.user_ata_a.to_account_info(),
                    to: ctx.accounts.vault_a.to_account_info(),
                    authority: pool.to_account_info(),
                },
                signer,
            ),
            amount_a,
        )?;
        token::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.user_ata_b.to_account_info(),
                    to: ctx.accounts.vault_b.to_account_info(),
                    authority: pool.to_account_info(),
                },
                signer,
            ),
            amount_b,
        )?;

        token::revoke(
            CpiContext::new(
                ctx.accounts.token_program.to_account_info(),
                Revoke {
                    source: ctx.accounts.user_ata_a.to_account_info(),
                    authority: ctx.accounts.user.to_account_info(),
                },
            ),
        )?;
        token::revoke(
            CpiContext::new(
                ctx.accounts.token_program.to_account_info(),
                Revoke {
                    source: ctx.accounts.user_ata_b.to_account_info(),
                    authority: ctx.accounts.user.to_account_info(),
                },
            ),
        )?;

        token::mint_to(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                MintTo {
                    mint: ctx.accounts.lp_mint.to_account_info(),
                    to: ctx.accounts.user_lp_ata.to_account_info(),
                    authority: pool.to_account_info(),
                },
                signer,
            ),
            lp_to_mint,
        )?;

        // Sync reserves to actual vault balances to prevent drift.
        pool.reserve_a = ctx.accounts.vault_a.amount;
        pool.reserve_b = ctx.accounts.vault_b.amount;

        emit!(LiquidityAdded {
            provider: ctx.accounts.user.key(),
            amount_a,
            amount_b,
            lp_minted: lp_to_mint,
        });

        Ok(())
    }

    pub fn remove_liquidity(
        ctx: Context<RemoveLiquidity>,
        lp_amount: u64,
        min_amount_a: u64,
        min_amount_b: u64,
    ) -> Result<()> {
        require!(lp_amount > 0, AmmError::ZeroAmount);

        let pool = &mut ctx.accounts.pool;
        let reserve_a = pool.reserve_a as u128;
        let reserve_b = pool.reserve_b as u128;
        let total_lp = ctx.accounts.lp_mint.supply as u128;
        require!(total_lp > 0, AmmError::InsufficientLiquidity);

        let amount_a = (lp_amount as u128)
            .checked_mul(reserve_a)
            .ok_or(AmmError::MathOverflow)?
            .checked_div(total_lp)
            .ok_or(AmmError::MathOverflow)? as u64;
        let amount_b = (lp_amount as u128)
            .checked_mul(reserve_b)
            .ok_or(AmmError::MathOverflow)?
            .checked_div(total_lp)
            .ok_or(AmmError::MathOverflow)? as u64;

        require!(
            amount_a >= min_amount_a && amount_b >= min_amount_b,
            AmmError::SlippageExceeded
        );

        let pool_bump = [pool.bump];
        let signer_seeds: [&[u8]; 4] = [
            b"pool",
            pool.token_a_mint.as_ref(),
            pool.token_b_mint.as_ref(),
            pool_bump.as_ref(),
        ];
        let signer = &[&signer_seeds[..]];

        token::burn(
            CpiContext::new(
                ctx.accounts.token_program.to_account_info(),
                Burn {
                    mint: ctx.accounts.lp_mint.to_account_info(),
                    from: ctx.accounts.user_lp_ata.to_account_info(),
                    authority: ctx.accounts.user.to_account_info(),
                },
            ),
            lp_amount,
        )?;

        token::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.vault_a.to_account_info(),
                    to: ctx.accounts.user_ata_a.to_account_info(),
                    authority: pool.to_account_info(),
                },
                signer,
            ),
            amount_a,
        )?;
        token::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.vault_b.to_account_info(),
                    to: ctx.accounts.user_ata_b.to_account_info(),
                    authority: pool.to_account_info(),
                },
                signer,
            ),
            amount_b,
        )?;

        pool.reserve_a = ctx.accounts.vault_a.amount;
        pool.reserve_b = ctx.accounts.vault_b.amount;

        emit!(LiquidityRemoved {
            provider: ctx.accounts.user.key(),
            amount_a,
            amount_b,
            lp_burned: lp_amount,
        });

        Ok(())
    }

    pub fn swap(
        ctx: Context<Swap>,
        amount_in: u64,
        min_amount_out: u64,
        a_to_b: bool,
    ) -> Result<()> {
        require!(amount_in > 0, AmmError::ZeroAmount);

        let pool = &mut ctx.accounts.pool;
        let fee_bps = pool.fee_bps as u128;

        let (reserve_in, reserve_out) = if a_to_b {
            (pool.reserve_a, pool.reserve_b)
        } else {
            (pool.reserve_b, pool.reserve_a)
        };
        require!(reserve_in > 0 && reserve_out > 0, AmmError::InsufficientLiquidity);

        let amount_out = compute_amount_out(amount_in, reserve_in, reserve_out, fee_bps)?;
        require!(amount_out >= min_amount_out, AmmError::SlippageExceeded);
        require!(amount_out < reserve_out, AmmError::InsufficientLiquidity);

        let pool_bump = [pool.bump];
        let signer_seeds: [&[u8]; 4] = [
            b"pool",
            pool.token_a_mint.as_ref(),
            pool.token_b_mint.as_ref(),
            pool_bump.as_ref(),
        ];
        let signer = &[&signer_seeds[..]];

        let (user_in, user_out, vault_in, vault_out) = if a_to_b {
            (
                ctx.accounts.user_ata_a.to_account_info(),
                ctx.accounts.user_ata_b.to_account_info(),
                ctx.accounts.vault_a.to_account_info(),
                ctx.accounts.vault_b.to_account_info(),
            )
        } else {
            (
                ctx.accounts.user_ata_b.to_account_info(),
                ctx.accounts.user_ata_a.to_account_info(),
                ctx.accounts.vault_b.to_account_info(),
                ctx.accounts.vault_a.to_account_info(),
            )
        };

        token::transfer(
            CpiContext::new(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: user_in,
                    to: vault_in,
                    authority: ctx.accounts.user.to_account_info(),
                },
            ),
            amount_in,
        )?;
        token::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: vault_out,
                    to: user_out,
                    authority: pool.to_account_info(),
                },
                signer,
            ),
            amount_out,
        )?;

        // Enforce constant-product invariant (with fees, k should be non-decreasing).
        let k_before = (pool.reserve_a as u128)
            .checked_mul(pool.reserve_b as u128)
            .ok_or(AmmError::MathOverflow)?;

        pool.reserve_a = ctx.accounts.vault_a.amount;
        pool.reserve_b = ctx.accounts.vault_b.amount;

        let k_after = (pool.reserve_a as u128)
            .checked_mul(pool.reserve_b as u128)
            .ok_or(AmmError::MathOverflow)?;
        require!(k_after >= k_before, AmmError::InvariantViolation);

        let price_impact_bps = compute_price_impact_bps(
            reserve_in as u128,
            reserve_out as u128,
            amount_in as u128,
            amount_out as u128,
        )?;

        emit!(SwapEvent {
            trader: ctx.accounts.user.key(),
            amount_in,
            amount_out,
            a_to_b,
            price_impact_bps,
        });

        Ok(())
    }
}

#[derive(Accounts)]
pub struct InitializePool<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    pub mint_a: Box<Account<Mint>>,
    pub mint_b: Box<Account<Mint>>,
    #[account(
        init,
        payer = payer,
        seeds = [b"pool", mint_a.key().as_ref(), mint_b.key().as_ref()],
        bump,
        space = 8 + Pool::LEN,
    )]
    pub pool: Box<Account<Pool>>,
    #[account(
        init,
        payer = payer,
        seeds = [b"lp_mint", pool.key().as_ref()],
        bump,
        mint::decimals = 9,
        mint::authority = pool,
    )]
    pub lp_mint: Box<Account<Mint>>,
    #[account(
        init,
        payer = payer,
        seeds = [b"vault", pool.key().as_ref(), mint_a.key().as_ref()],
        bump,
        token::mint = mint_a,
        token::authority = pool,
    )]
    pub vault_a: Box<Account<TokenAccount>>,
    #[account(
        init,
        payer = payer,
        seeds = [b"vault", pool.key().as_ref(), mint_b.key().as_ref()],
        bump,
        token::mint = mint_b,
        token::authority = pool,
    )]
    pub vault_b: Box<Account<TokenAccount>>,
    pub token_program: Program<Token>,
    pub system_program: Program<System>,
    pub rent: Sysvar<Rent>,
}

#[derive(Accounts)]
pub struct AddLiquidity<'info> {
    #[account(mut)]
    pub user: Signer<'info>,
    #[account(
        mut,
        has_one = lp_mint,
        constraint = pool.vault_a == vault_a.key(),
        constraint = pool.vault_b == vault_b.key(),
    )]
    pub pool: Box<Account<Pool>>,
    #[account(
        mut,
        constraint = vault_a.mint == pool.token_a_mint,
        constraint = vault_a.owner == pool.key(),
    )]
    pub vault_a: Box<Account<TokenAccount>>,
    #[account(
        mut,
        constraint = vault_b.mint == pool.token_b_mint,
        constraint = vault_b.owner == pool.key(),
    )]
    pub vault_b: Box<Account<TokenAccount>>,
    #[account(mut)]
    pub lp_mint: Box<Account<Mint>>,
    #[account(
        mut,
        constraint = user_ata_a.mint == pool.token_a_mint,
        constraint = user_ata_a.owner == user.key(),
    )]
    pub user_ata_a: Box<Account<TokenAccount>>,
    #[account(
        mut,
        constraint = user_ata_b.mint == pool.token_b_mint,
        constraint = user_ata_b.owner == user.key(),
    )]
    pub user_ata_b: Box<Account<TokenAccount>>,
    #[account(
        init_if_needed,
        payer = user,
        associated_token::mint = lp_mint,
        associated_token::authority = user,
    )]
    pub user_lp_ata: Box<Account<TokenAccount>>,
    pub associated_token_program: Program<AssociatedToken>,
    pub token_program: Program<Token>,
    pub system_program: Program<System>,
}

#[derive(Accounts)]
pub struct RemoveLiquidity<'info> {
    #[account(mut)]
    pub user: Signer<'info>,
    #[account(
        mut,
        has_one = lp_mint,
        constraint = pool.vault_a == vault_a.key(),
        constraint = pool.vault_b == vault_b.key(),
    )]
    pub pool: Box<Account<Pool>>,
    #[account(
        mut,
        constraint = vault_a.mint == pool.token_a_mint,
        constraint = vault_a.owner == pool.key(),
    )]
    pub vault_a: Box<Account<TokenAccount>>,
    #[account(
        mut,
        constraint = vault_b.mint == pool.token_b_mint,
        constraint = vault_b.owner == pool.key(),
    )]
    pub vault_b: Box<Account<TokenAccount>>,
    #[account(mut)]
    pub lp_mint: Box<Account<Mint>>,
    #[account(
        mut,
        constraint = user_ata_a.mint == pool.token_a_mint,
        constraint = user_ata_a.owner == user.key(),
    )]
    pub user_ata_a: Box<Account<TokenAccount>>,
    #[account(
        mut,
        constraint = user_ata_b.mint == pool.token_b_mint,
        constraint = user_ata_b.owner == user.key(),
    )]
    pub user_ata_b: Box<Account<TokenAccount>>,
    #[account(
        mut,
        constraint = user_lp_ata.mint == lp_mint.key(),
        constraint = user_lp_ata.owner == user.key(),
    )]
    pub user_lp_ata: Box<Account<TokenAccount>>,
    pub token_program: Program<Token>,
}

#[derive(Accounts)]
pub struct Swap<'info> {
    #[account(mut)]
    pub user: Signer<'info>,
    #[account(
        mut,
        constraint = pool.vault_a == vault_a.key(),
        constraint = pool.vault_b == vault_b.key(),
    )]
    pub pool: Box<Account<Pool>>,
    #[account(
        mut,
        constraint = vault_a.mint == pool.token_a_mint,
        constraint = vault_a.owner == pool.key(),
    )]
    pub vault_a: Box<Account<TokenAccount>>,
    #[account(
        mut,
        constraint = vault_b.mint == pool.token_b_mint,
        constraint = vault_b.owner == pool.key(),
    )]
    pub vault_b: Box<Account<TokenAccount>>,
    #[account(
        mut,
        constraint = user_ata_a.mint == pool.token_a_mint,
        constraint = user_ata_a.owner == user.key(),
    )]
    pub user_ata_a: Box<Account<TokenAccount>>,
    #[account(
        mut,
        constraint = user_ata_b.mint == pool.token_b_mint,
        constraint = user_ata_b.owner == user.key(),
    )]
    pub user_ata_b: Box<Account<TokenAccount>>,
    pub token_program: Program<Token>,
}

#[account]
pub struct Pool {
    pub token_a_mint: Pubkey,
    pub token_b_mint: Pubkey,
    pub vault_a: Pubkey,
    pub vault_b: Pubkey,
    pub lp_mint: Pubkey,
    pub bump: u8,
    pub lp_bump: u8,
    pub vault_a_bump: u8,
    pub vault_b_bump: u8,
    pub fee_bps: u16,
    pub reserve_a: u64,
    pub reserve_b: u64,
}

impl Pool {
    pub const LEN: usize = 32 * 5 + 4 + 2 + 8 + 8;
}

#[event]
pub struct SwapEvent {
    pub trader: Pubkey,
    pub amount_in: u64,
    pub amount_out: u64,
    pub a_to_b: bool,
    pub price_impact_bps: u16,
}

#[event]
pub struct LiquidityAdded {
    pub provider: Pubkey,
    pub amount_a: u64,
    pub amount_b: u64,
    pub lp_minted: u64,
}

#[event]
pub struct LiquidityRemoved {
    pub provider: Pubkey,
    pub amount_a: u64,
    pub amount_b: u64,
    pub lp_burned: u64,
}

#[error_code]
pub enum AmmError {
    #[msg("Token mint order is invalid; mint_a must be < mint_b.")]
    InvalidMintOrder,
    #[msg("Fee must be < 10000 bps.")]
    InvalidFee,
    #[msg("Insufficient liquidity.")]
    InsufficientLiquidity,
    #[msg("Amount is zero.")]
    ZeroAmount,
    #[msg("Slippage exceeded.")]
    SlippageExceeded,
    #[msg("Math overflow.")]
    MathOverflow,
    #[msg("Invariant check failed.")]
    InvariantViolation,
    #[msg("Missing PDA bump.")]
    MissingBump,
}

fn quote(amount_a: u64, reserve_a: u128, reserve_b: u128) -> Result<u64> {
    let amount_b = (amount_a as u128)
        .checked_mul(reserve_b)
        .ok_or(AmmError::MathOverflow)?
        .checked_div(reserve_a)
        .ok_or(AmmError::MathOverflow)?;
    Ok(amount_b as u64)
}

fn compute_amount_out(
    amount_in: u64,
    reserve_in: u64,
    reserve_out: u64,
    fee_bps: u128,
) -> Result<u64> {
    let amount_in_u128 = amount_in as u128;
    let reserve_in_u128 = reserve_in as u128;
    let reserve_out_u128 = reserve_out as u128;
    let fee_multiplier = FEE_BPS_DENOMINATOR
        .checked_sub(fee_bps)
        .ok_or(AmmError::MathOverflow)?;

    let amount_in_with_fee = amount_in_u128
        .checked_mul(fee_multiplier)
        .ok_or(AmmError::MathOverflow)?;

    let numerator = reserve_out_u128
        .checked_mul(amount_in_with_fee)
        .ok_or(AmmError::MathOverflow)?;
    let denominator = reserve_in_u128
        .checked_mul(FEE_BPS_DENOMINATOR)
        .ok_or(AmmError::MathOverflow)?
        .checked_add(amount_in_with_fee)
        .ok_or(AmmError::MathOverflow)?;

    let amount_out = numerator
        .checked_div(denominator)
        .ok_or(AmmError::MathOverflow)?;
    Ok(amount_out as u64)
}

fn compute_price_impact_bps(
    reserve_in: u128,
    reserve_out: u128,
    amount_in: u128,
    amount_out: u128,
) -> Result<u16> {
    // price = reserve_out / reserve_in; use fixed-point scaling to avoid floats.
    let scale: u128 = 1_000_000_000; // 1e9
    let price_before = reserve_out
        .checked_mul(scale)
        .ok_or(AmmError::MathOverflow)?
        .checked_div(reserve_in)
        .ok_or(AmmError::MathOverflow)?;

    let new_reserve_in = reserve_in
        .checked_add(amount_in)
        .ok_or(AmmError::MathOverflow)?;
    let new_reserve_out = reserve_out
        .checked_sub(amount_out)
        .ok_or(AmmError::MathOverflow)?;

    let price_after = new_reserve_out
        .checked_mul(scale)
        .ok_or(AmmError::MathOverflow)?
        .checked_div(new_reserve_in)
        .ok_or(AmmError::MathOverflow)?;

    let impact = if price_before > price_after {
        price_before
            .checked_sub(price_after)
            .ok_or(AmmError::MathOverflow)?
            .checked_mul(FEE_BPS_DENOMINATOR)
            .ok_or(AmmError::MathOverflow)?
            .checked_div(price_before)
            .ok_or(AmmError::MathOverflow)?
    } else {
        0
    };

    Ok(impact as u16)
}

fn integer_sqrt(value: u128) -> u128 {
    if value == 0 {
        return 0;
    }
    let mut x0 = value / 2 + 1;
    let mut x1 = (x0 + value / x0) / 2;
    while x1 < x0 {
        x0 = x1;
        x1 = (x0 + value / x0) / 2;
    }
    x0
}
