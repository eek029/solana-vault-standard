use anchor_lang::prelude::*;
use anchor_spl::{
    token_2022::Token2022,
    token_interface::{mint_to, Mint, MintTo, TokenAccount},
};

use crate::constants::{INVESTMENT_REQUEST_SEED, SHARES_MINT_SEED, VAULT_SEED};
use crate::error::VaultError;
use crate::events::InvestmentClaimed;
use crate::state::{CreditVault, InvestmentRequest, RequestStatus};

#[cfg(feature = "modules")]
use svs_module_hooks as module_hooks;

/// `claim_deposit` transfers already-approved shares to the investor.
///
/// # SPEC COMPLIANCE — SVS-11 §4.3 "Inalienable Claim Right"
///
/// It is STRICTLY PROHIBITED to check KYC attestation or FrozenAccount status
/// in this instruction. The `approve_deposit` instruction is the sole compliance
/// gate. Once a deposit has been approved:
///
///   1. The investor's assets are already inside the vault (locked in deposit_vault).
///   2. Shares have been calculated and committed to the InvestmentRequest account.
///   3. Blocking claim would constitute confiscation of the investor's property —
///      a critical security and legal violation.
///
/// If a compliance event occurs *after* approval (e.g., account frozen), the
/// manager must use the compliance tooling (freeze/seize) that operates on the
/// shares *after* they are minted, not prevent the claim from completing.
#[derive(Accounts)]
pub struct ClaimDeposit<'info> {
    #[account(mut)]
    pub investor: Signer<'info>,

    #[account(
        mut,
        seeds = [VAULT_SEED, vault.asset_mint.as_ref(), &vault.vault_id.to_le_bytes()],
        bump = vault.bump,
    )]
    pub vault: Account<'info, CreditVault>,

    #[account(
        mut,
        close = investor,
        has_one = vault,
        seeds = [INVESTMENT_REQUEST_SEED, vault.key().as_ref(), investor.key().as_ref()],
        bump = investment_request.bump,
        constraint = investment_request.status == RequestStatus::Approved @ VaultError::RequestNotApproved,
        constraint = investor.key() == investment_request.investor,
    )]
    pub investment_request: Account<'info, InvestmentRequest>,

    #[account(
        mut,
        seeds = [SHARES_MINT_SEED, vault.key().as_ref()],
        bump,
        constraint = shares_mint.key() == vault.shares_mint,
    )]
    pub shares_mint: InterfaceAccount<'info, Mint>,

    #[account(
        mut,
        associated_token::mint = shares_mint,
        associated_token::authority = investor,
        associated_token::token_program = token_2022_program,
    )]
    pub investor_shares_account: InterfaceAccount<'info, TokenAccount>,

    pub token_2022_program: Program<'info, Token2022>,
    pub system_program: Program<'info, System>,
}

pub fn handler(ctx: Context<ClaimDeposit>) -> Result<()> {
    // NOTE: No KYC or freeze check here — see module-level doc comment above.

    let shares = ctx.accounts.investment_request.shares_claimable;
    let amount_locked = ctx.accounts.investment_request.amount_locked;

    require!(shares > 0, VaultError::ZeroAmount);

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

    // Mint the approved shares to the investor's Token-2022 ATA.
    mint_to(
        CpiContext::new_with_signer(
            ctx.accounts.token_2022_program.to_account_info(),
            MintTo {
                mint: ctx.accounts.shares_mint.to_account_info(),
                to: ctx.accounts.investor_shares_account.to_account_info(),
                authority: ctx.accounts.vault.to_account_info(),
            },
            &[vault_seeds],
        ),
        shares,
    )?;

    // Update vault accounting: move assets from the approved bucket into
    // total_assets and record the newly minted shares.
    let vault = &mut ctx.accounts.vault;
    vault.total_approved_deposits = vault
        .total_approved_deposits
        .checked_sub(amount_locked)
        .ok_or(VaultError::MathOverflow)?;
    vault.total_assets = vault
        .total_assets
        .checked_add(amount_locked)
        .ok_or(VaultError::MathOverflow)?;
    vault.total_shares = vault
        .total_shares
        .checked_add(shares)
        .ok_or(VaultError::MathOverflow)?;

    // Optional: set share-lock start time if the locks module is active.
    #[cfg(feature = "modules")]
    {
        let remaining = ctx.remaining_accounts;
        let vault_key = vault.key();
        let timestamp = Clock::get()?.unix_timestamp;
        module_hooks::set_share_lock(remaining, &crate::ID, &vault_key, timestamp)?;
    }

    emit!(InvestmentClaimed {
        vault: vault.key(),
        investor: ctx.accounts.investor.key(),
        shares,
    });

    Ok(())
}
