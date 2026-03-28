use anchor_lang::prelude::*;
use anchor_spl::token_interface::{
    transfer_checked, Mint, TokenAccount, TokenInterface, TransferChecked,
};

use crate::constants::VAULT_SEED;
use crate::error::VaultError;
use crate::events::DrawDownEvent;
use crate::state::CreditVault;

#[derive(Accounts)]
pub struct DrawDown<'info> {
    pub manager: Signer<'info>,

    #[account(
        has_one = manager,
        seeds = [VAULT_SEED, vault.asset_mint.as_ref(), &vault.vault_id.to_le_bytes()],
        bump = vault.bump,
    )]
    pub vault: Account<'info, CreditVault>,

    #[account(
        mut,
        constraint = deposit_vault.key() == vault.deposit_vault,
    )]
    pub deposit_vault: InterfaceAccount<'info, TokenAccount>,

    /// Any asset-mint account -- credit vault capital is deployed off-chain.
    #[account(
        mut,
        constraint = destination.mint == vault.asset_mint,
    )]
    pub destination: InterfaceAccount<'info, TokenAccount>,

    #[account(constraint = asset_mint.key() == vault.asset_mint)]
    pub asset_mint: InterfaceAccount<'info, Mint>,

    pub asset_token_program: Interface<'info, TokenInterface>,
}

/// Draw down capital from the vault to deploy into a credit position.
///
/// IMPORTANT: `total_assets` is intentionally NOT decremented. The drawn-down
/// capital still "belongs" to the fund economically — it has merely changed
/// custody to the borrower. The NAV oracle reflects this off-chain credit
/// position at mark-to-market. When the borrower repays, `repay` increments
/// `total_assets` to capture the realised yield.
///
/// The emitted event includes a `remaining_liquidity` field for superior
/// on-chain traceability of available liquidity vs. deployed capital.
pub fn handler(ctx: Context<DrawDown>, amount: u64) -> Result<()> {
    require!(!ctx.accounts.vault.paused, VaultError::VaultPaused);
    require!(amount > 0, VaultError::ZeroAmount);

    // Free liquidity = on-chain balance minus amounts already committed to
    // pending/approved deposits (those are earmarked and must not be lent out).
    let available = ctx
        .accounts
        .deposit_vault
        .amount
        .checked_sub(ctx.accounts.vault.total_pending_deposits)
        .and_then(|v| v.checked_sub(ctx.accounts.vault.total_approved_deposits))
        .ok_or(VaultError::MathOverflow)?;
    require!(available >= amount, VaultError::InsufficientLiquidity);

    let asset_mint_key = ctx.accounts.vault.asset_mint;
    let vault_id_bytes = ctx.accounts.vault.vault_id.to_le_bytes();
    let vault_bump_bytes = [ctx.accounts.vault.bump];
    let vault_seeds: &[&[u8]] = &[
        VAULT_SEED,
        asset_mint_key.as_ref(),
        &vault_id_bytes,
        &vault_bump_bytes,
    ];

    transfer_checked(
        CpiContext::new_with_signer(
            ctx.accounts.asset_token_program.to_account_info(),
            TransferChecked {
                from: ctx.accounts.deposit_vault.to_account_info(),
                mint: ctx.accounts.asset_mint.to_account_info(),
                to: ctx.accounts.destination.to_account_info(),
                authority: ctx.accounts.vault.to_account_info(),
            },
            &[vault_seeds],
        ),
        amount,
        ctx.accounts.asset_mint.decimals,
    )?;

    // remaining_liquidity after this draw-down for superior traceability.
    let remaining_liquidity = available
        .checked_sub(amount)
        .ok_or(VaultError::MathOverflow)?;

    emit!(DrawDownEvent {
        vault: ctx.accounts.vault.key(),
        amount,
        destination: ctx.accounts.destination.key(),
        remaining_liquidity,
    });

    Ok(())
}
