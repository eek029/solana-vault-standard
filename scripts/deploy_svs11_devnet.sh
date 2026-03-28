#!/bin/bash

# ==============================================================================
# SVS-11 Devnet Deployment Script
# ==============================================================================
set -e

echo "🚀 Starting SVS-11 Devnet Deployment Process..."

# 1. Configure CLI for Devnet
echo "🔧 Configuring Solana CLI for Devnet..."
solana config set --url devnet

# 2. Ensure sufficient SOL balance
echo "💰 Checking SOL balance and requesting Airdrop..."
CURRENT_BALANCE=$(solana balance | grep -o -E '[0-9]+(\.[0-9]+)?')

# Convert string to integer for basic comparison (rough check)
if (( $(echo "$CURRENT_BALANCE < 2.0" | bc -l) )); then
    echo "⚠️ Balance is below 2 SOL. Attempting airdrop..."
    # Attempt airdrop with fallback for rate limits
    if ! solana airdrop 2; then
        echo "❌ Airdrop failed (likely rate-limited)."
        echo "Please fund your wallet manually at https://faucet.solana.com/"
        echo "Wallet Address: $(solana address)"
        echo "Run this script again once funded!"
        exit 1
    fi
    echo "✅ Airdrop successful!"
else
    echo "✅ Sufficient balance detected ($CURRENT_BALANCE SOL)."
fi

# 3. Optimized Build for SVS-11
echo "🛠️ Building SVS-11 program with modules feature..."
# Using anchor build to guarantee proper BPF targeting and IDL generation
anchor build -p svs_11 -- --features modules

# Verify build output exists
if [ ! -f "target/deploy/svs_11.so" ]; then
    echo "❌ Build failed: target/deploy/svs_11.so not found."
    exit 1
fi

# 4. Deploy Program
echo "🚢 Deploying SVS-11 to Devnet..."
solana program deploy target/deploy/svs_11.so

echo "🎉 Deployment Complete!"
echo "Please update the PR_TEMPLATE_SVS11.md with the new Program ID."
