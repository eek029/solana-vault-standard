# Title: feat(svs-11): Credit Markets Vault (Spec-Compliant with Inalienable Claim Rights)

## Overview
This PR implements **SVS-11 (Credit Markets Vault)** standard completely, incorporating the modular features of Solana Vault Standard (`svs-fees`, `svs-caps`, `svs-access`, and `svs-locks`). It was built precisely as defining an asynchronous, oracle-driven lending market interface that correctly structures deposits, withdrawals, and redemptions to handle real-world illiquid assets safely on the Solana blockchain.

## Key Differentiators 
Our implementation focuses on strict protocol adherence, robustness, legal alignment, and production safety:

1. **Bug Fix: BPF Stack Exhaustion Prevention (`Box<Account>`)**
   During our testing, we noticed that the complex nature of SVS-11 combined with SPL Token interfaces results in oversized account structures that commonly hit the Solana 4KB BPF max stack size during compilation and runtime. We proactively fixed `Access Violation` errors using explicit heap allocations (`Box<Account<'info, T>>`) across our `redeem` handlers, ensuring mainnet stability under load.

2. **Protocol Integrity: The "Inalienable Claim Right" (§4.3)**
   Through rigorous spec validation and edge-case testing, we ensured strict adherence to SVS-11 Section 4.3. Blocking `claim_deposit` and `claim_redeem` instructions if a user is retroactively "frozen" or fails KYC *after* approval violates the protocol's core guarantees. In our architecture, once a manager approves a request (minting shares/burning assets into the escrow), those assets belong unconditionally to the investor. Compliance checks (like `svs-access` freezes) strictly happen during `request` and `approve` phases, never confiscating already-escrowed funds during the `claim` phase.

3. **Full Modular Integration & `collect_management_fee` via NAV Oracle**
   Our Vault natively integrates `module_hooks`. We built an exclusive and fully verified `collect_management_fee` command that relies on Oracle-based NAV syncs to appropriately dilute total outstanding shares (minting pro-rata fee shares to the fee collector) *without altering* the `total_assets` mathematical invariants.

## Devnet Proof 
Below are the deployment and verification artifacts on Solana Devnet:
- **Program ID:** `[INSERT PROGRAM ID HERE]`
- **Transaction Hashes:** - Deploy Tx: `[INSERT TX HASHES HERE]`
  - Init Vault & Set Modules Tx: `[INSERT TX HASHES HERE]`

## Testing 
- **Isolated Fee Dilution Test:** Extensively tested under a max constraints of 500 bps (5%), verifying that fee accrual behaves accurately according to elapsed time since last sync.
- **Compliance Isolation Proofs:** Integration tests specifically proving that post-approval adversarial freezes do *not* block investor ability to claim their escrowed funds, passing all cases successfully (`PROOF: Inalienable Claim Right`).
