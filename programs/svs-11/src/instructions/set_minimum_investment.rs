use anchor_lang::prelude::*;

use crate::constants::VAULT_SEED;
use crate::error::VaultError;
use crate::events::MinimumInvestmentUpdated;
use crate::state::CreditVault;

/// Accounts for `set_minimum_investment`.
///
/// Only the vault authority can update the minimum investment threshold.
/// The manager is intentionally excluded — this is a governance parameter,
/// not an operational one.
#[derive(Accounts)]
pub struct SetMinimumInvestment<'info> {
    #[account(
        constraint = authority.key() == vault.authority @ VaultError::Unauthorized,
    )]
    pub authority: Signer<'info>,

    #[account(
        mut,
        seeds = [VAULT_SEED, vault.asset_mint.as_ref(), &vault.vault_id.to_le_bytes()],
        bump = vault.bump,
    )]
    pub vault: Account<'info, CreditVault>,
}

/// Update the minimum deposit ticket size.
///
/// Allows the vault authority to raise or lower the minimum investment
/// after initialization (e.g., to reflect USD-equivalent thresholds as
/// the asset price changes, or to open the fund to retail investors).
pub fn handler(ctx: Context<SetMinimumInvestment>, new_minimum: u64) -> Result<()> {
    let old_minimum = ctx.accounts.vault.minimum_investment;
    ctx.accounts.vault.minimum_investment = new_minimum;

    emit!(MinimumInvestmentUpdated {
        vault: ctx.accounts.vault.key(),
        old_minimum,
        new_minimum,
    });

    Ok(())
}
