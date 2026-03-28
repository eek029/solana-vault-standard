use anchor_lang::prelude::*;
use anchor_spl::token_interface::{
    close_account, transfer_checked, CloseAccount, Mint, TokenAccount, TokenInterface,
    TransferChecked,
};

use crate::constants::{CLAIMABLE_TOKENS_SEED, REDEMPTION_REQUEST_SEED, VAULT_SEED};
use crate::error::VaultError;
use crate::events::RedemptionClaimed;
use crate::state::{CreditVault, RedemptionRequest, RequestStatus};

/// `claim_redeem` transfers approved redemption assets from the claimable escrow
/// to the investor's wallet and closes the temporary escrow account.
///
/// # SPEC COMPLIANCE — SVS-11 §4.3 "Inalienable Claim Right" (Redemption Mirror)
///
/// KYC attestation and FrozenAccount checks are STRICTLY PROHIBITED here.
/// At `approve_redeem` time:
///   1. The vault's shares were already burned from the redemption escrow.
///   2. The net assets were moved into the investor's `claimable_tokens` escrow.
///   3. `total_assets` and `total_shares` have already been decremented.
///
/// The assets in `claimable_tokens` belong unconditionally to the investor.
/// Blocking this claim would constitute confiscation of the investor's property.
/// Post-approval compliance actions (freeze, seize) must target other share
/// positions, not this already-approved redemption.
#[derive(Accounts)]
pub struct ClaimRedeem<'info> {
    #[account(mut)]
    pub investor: Signer<'info>,

    #[account(
        seeds = [VAULT_SEED, vault.asset_mint.as_ref(), &vault.vault_id.to_le_bytes()],
        bump = vault.bump,
    )]
    pub vault: Box<Account<'info, CreditVault>>,

    #[account(
        mut,
        close = investor,
        has_one = vault,
        seeds = [REDEMPTION_REQUEST_SEED, vault.key().as_ref(), investor.key().as_ref()],
        bump = redemption_request.bump,
        constraint = redemption_request.status == RequestStatus::Approved @ VaultError::RequestNotApproved,
        constraint = investor.key() == redemption_request.investor,
    )]
    pub redemption_request: Box<Account<'info, RedemptionRequest>>,

    #[account(constraint = asset_mint.key() == vault.asset_mint)]
    pub asset_mint: Box<InterfaceAccount<'info, Mint>>,

    #[account(
        mut,
        seeds = [CLAIMABLE_TOKENS_SEED, vault.key().as_ref(), investor.key().as_ref()],
        bump,
    )]
    pub claimable_tokens: Box<InterfaceAccount<'info, TokenAccount>>,

    #[account(
        mut,
        constraint = investor_token_account.mint == vault.asset_mint,
        constraint = investor_token_account.owner == investor.key(),
    )]
    pub investor_token_account: Box<InterfaceAccount<'info, TokenAccount>>,

    pub asset_token_program: Interface<'info, TokenInterface>,
    pub system_program: Program<'info, System>,
}

pub fn handler(ctx: Context<ClaimRedeem>) -> Result<()> {
    // NOTE: No KYC or freeze check — see module-level doc comment above.

    let assets = ctx.accounts.redemption_request.assets_claimable;
    require!(assets > 0, VaultError::ZeroAmount);

    let asset_mint_key = ctx.accounts.vault.asset_mint;
    let vault_id_bytes = ctx.accounts.vault.vault_id.to_le_bytes();
    let vault_bump_bytes = [ctx.accounts.vault.bump];
    let vault_seeds: &[&[u8]] = &[
        VAULT_SEED,
        asset_mint_key.as_ref(),
        &vault_id_bytes,
        &vault_bump_bytes,
    ];

    // Transfer approved assets from escrow → investor wallet.
    transfer_checked(
        CpiContext::new_with_signer(
            ctx.accounts.asset_token_program.to_account_info(),
            TransferChecked {
                from: ctx.accounts.claimable_tokens.to_account_info(),
                mint: ctx.accounts.asset_mint.to_account_info(),
                to: ctx.accounts.investor_token_account.to_account_info(),
                authority: ctx.accounts.vault.to_account_info(),
            },
            &[vault_seeds],
        ),
        assets,
        ctx.accounts.asset_mint.decimals,
    )?;

    // Close the ephemeral claimable-tokens escrow; lamports returned to investor.
    close_account(CpiContext::new_with_signer(
        ctx.accounts.asset_token_program.to_account_info(),
        CloseAccount {
            account: ctx.accounts.claimable_tokens.to_account_info(),
            destination: ctx.accounts.investor.to_account_info(),
            authority: ctx.accounts.vault.to_account_info(),
        },
        &[vault_seeds],
    ))?;

    emit!(RedemptionClaimed {
        vault: ctx.accounts.vault.key(),
        investor: ctx.accounts.investor.key(),
        assets,
    });

    Ok(())
}
