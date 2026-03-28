use anchor_lang::prelude::*;
use anchor_spl::{
    token_2022::Token2022,
    token_interface::{mint_to, Mint, MintTo, TokenAccount},
};

use crate::constants::{SHARES_MINT_SEED, VAULT_SEED};
use crate::error::VaultError;
use crate::events::ManagementFeeCollected;
use crate::math;
use crate::state::CreditVault;

#[cfg(feature = "modules")]
use crate::state::{FeeConfig, FEE_CONFIG_SEED};

/// Collect accrued management fees.
///
/// The fee is expressed as an annual percentage of `total_assets` (in bps).
/// We compute the pro-rata fee for the time elapsed since `last_fee_collection`,
/// convert it to shares at the current oracle NAV, and mint those shares directly
/// to the `fee_collector` account. This is the standard "dilutive fee" approach:
/// new shares are issued, slightly diluting existing holders rather than
/// requiring an asset transfer.
///
/// This instruction is gated behind the `modules` feature to prevent usage
/// without a properly initialised FeeConfig.
#[cfg(feature = "modules")]
#[derive(Accounts)]
pub struct CollectManagementFee<'info> {
    pub manager: Signer<'info>,

    #[account(
        mut,
        has_one = manager,
        seeds = [VAULT_SEED, vault.asset_mint.as_ref(), &vault.vault_id.to_le_bytes()],
        bump = vault.bump,
    )]
    pub vault: Account<'info, CreditVault>,

    #[account(
        mut,
        seeds = [FEE_CONFIG_SEED, vault.key().as_ref()],
        bump = fee_config.bump,
        has_one = vault,
    )]
    pub fee_config: Account<'info, FeeConfig>,

    #[account(
        mut,
        seeds = [SHARES_MINT_SEED, vault.key().as_ref()],
        bump,
        constraint = shares_mint.key() == vault.shares_mint,
    )]
    pub shares_mint: InterfaceAccount<'info, Mint>,

    /// The fee recipient's shares token account (must hold vault shares).
    #[account(
        mut,
        constraint = fee_collector.mint == vault.shares_mint,
        constraint = fee_collector.owner == fee_config.fee_recipient,
    )]
    pub fee_collector: InterfaceAccount<'info, TokenAccount>,

    /// CHECK: Oracle account validated in handler via read_and_validate_oracle
    pub nav_oracle: UncheckedAccount<'info>,

    pub token_2022_program: Program<'info, Token2022>,
}

#[cfg(feature = "modules")]
pub fn collect_management_fee_handler(ctx: Context<CollectManagementFee>) -> Result<()> {
    require!(!ctx.accounts.vault.paused, VaultError::VaultPaused);

    let clock = Clock::get()?;
    let now = clock.unix_timestamp;
    let last = ctx.accounts.fee_config.last_fee_collection;
    let seconds_elapsed = now.saturating_sub(last);

    if seconds_elapsed <= 0 {
        // No time has passed — nothing to collect.
        return Ok(());
    }

    let total_assets = ctx.accounts.vault.total_assets;
    let fee_bps = ctx.accounts.fee_config.management_fee_bps;

    // fee_assets = total_assets * fee_bps * seconds_elapsed / (10000 * SECONDS_PER_YEAR)
    let fee_assets = svs_fees::accrue_management_fee(total_assets, fee_bps, seconds_elapsed)
        .map_err(|_| VaultError::MathOverflow)?;

    if fee_assets == 0 {
        ctx.accounts.fee_config.last_fee_collection = now;
        return Ok(());
    }

    // Read oracle price to convert fee_assets → fee_shares.
    let price = crate::oracle::read_and_validate_oracle(
        &ctx.accounts.nav_oracle.to_account_info(),
        &ctx.accounts.vault,
        &clock,
    )?;

    let fee_shares = math::assets_to_shares(fee_assets, price)?;
    require!(fee_shares > 0, VaultError::ZeroAmount);

    // Build vault PDA signer seeds for the mint_to CPI.
    let asset_mint_key = ctx.accounts.vault.asset_mint;
    let vault_id_bytes = ctx.accounts.vault.vault_id.to_le_bytes();
    let vault_bump_bytes = [ctx.accounts.vault.bump];
    let vault_seeds: &[&[u8]] = &[
        VAULT_SEED,
        asset_mint_key.as_ref(),
        &vault_id_bytes,
        &vault_bump_bytes,
    ];

    // Mint fee shares to the fee_collector account.
    mint_to(
        CpiContext::new_with_signer(
            ctx.accounts.token_2022_program.to_account_info(),
            MintTo {
                mint: ctx.accounts.shares_mint.to_account_info(),
                to: ctx.accounts.fee_collector.to_account_info(),
                authority: ctx.accounts.vault.to_account_info(),
            },
            &[vault_seeds],
        ),
        fee_shares,
    )?;

    // Update accounting: minting new shares increases total_shares (dilutes holders).
    // total_assets is NOT changed — the fee is implicitly charged by dilution.
    let vault = &mut ctx.accounts.vault;
    vault.total_shares = vault
        .total_shares
        .checked_add(fee_shares)
        .ok_or(VaultError::MathOverflow)?;

    // Record the timestamp so the next call computes elapsed from now.
    ctx.accounts.fee_config.last_fee_collection = now;

    emit!(ManagementFeeCollected {
        vault: vault.key(),
        fee_assets,
        fee_shares,
        collected_at: now,
    });

    Ok(())
}
