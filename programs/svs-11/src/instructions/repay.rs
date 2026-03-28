use anchor_lang::prelude::*;
use anchor_spl::token_interface::{
    transfer_checked, Mint, TokenAccount, TokenInterface, TransferChecked,
};

use crate::constants::VAULT_SEED;
use crate::error::VaultError;
use crate::events::Repayment;
use crate::state::CreditVault;

#[derive(Accounts)]
pub struct Repay<'info> {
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
        constraint = manager_token_account.mint == vault.asset_mint,
        constraint = manager_token_account.owner == manager.key(),
    )]
    pub manager_token_account: InterfaceAccount<'info, TokenAccount>,

    #[account(
        mut,
        constraint = deposit_vault.key() == vault.deposit_vault,
    )]
    pub deposit_vault: InterfaceAccount<'info, TokenAccount>,

    #[account(constraint = asset_mint.key() == vault.asset_mint)]
    pub asset_mint: InterfaceAccount<'info, Mint>,

    pub asset_token_program: Interface<'info, TokenInterface>,
}

/// Repay borrowed capital + yield back to the vault.
///
/// The `amount` parameter is the TOTAL amount being returned (principal + interest).
/// `total_assets` is updated unconditionally: this correctly accounts for both
/// plain principal repayment and for any yield accrued while the capital was deployed.
/// The NAV oracle reflects the mark-to-market price at a point in time; the actual
/// yield realised on repayment is what increases `total_assets` and thus NAV for
/// existing share-holders.
pub fn handler(ctx: Context<Repay>, amount: u64) -> Result<()> {
    require!(amount > 0, VaultError::ZeroAmount);
    require!(!ctx.accounts.vault.paused, VaultError::VaultPaused);

    transfer_checked(
        CpiContext::new(
            ctx.accounts.asset_token_program.to_account_info(),
            TransferChecked {
                from: ctx.accounts.manager_token_account.to_account_info(),
                mint: ctx.accounts.asset_mint.to_account_info(),
                to: ctx.accounts.deposit_vault.to_account_info(),
                authority: ctx.accounts.manager.to_account_info(),
            },
        ),
        amount,
        ctx.accounts.asset_mint.decimals,
    )?;

    // Update total_assets to reflect the repaid capital + any yield.
    // When the manager drew down, total_assets was NOT decremented (capital
    // remained "in" the vault — just deployed). On repayment we add the full
    // `amount`, capturing any accrued interest as NAV appreciation.
    let vault = &mut ctx.accounts.vault;
    vault.total_assets = vault
        .total_assets
        .checked_add(amount)
        .ok_or(VaultError::MathOverflow)?;

    emit!(Repayment {
        vault: vault.key(),
        amount,
    });

    Ok(())
}
