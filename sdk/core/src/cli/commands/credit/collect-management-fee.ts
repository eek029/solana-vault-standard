import { Command } from "commander";
import { Program } from "@coral-xyz/anchor";
import { PublicKey } from "@solana/web3.js";
import { createContext } from "../../middleware";
import { getGlobalOptions } from "../../index";
import { CreditVault } from "../../../credit-vault";
import { findIdlPath, loadIdl, resolveVaultArg } from "../../utils";

export function registerCollectManagementFeeCommand(program: Command): void {
  program
    .command("collect-management-fee")
    .description("Collect accrued management fees by minting pro-rata shares to the fee collector (manager only)")
    .argument("<vault>", "Vault address or alias")
    .requiredOption("--nav-oracle <pubkey>", "NAV oracle account")
    .requiredOption("--fee-collector <pubkey>", "Fee collector account (shares ATA)")
    .option("--program-id <pubkey>", "Program ID")
    .option("--asset-mint <pubkey>", "Asset mint")
    .option("--vault-id <number>", "Vault ID", "1")
    .action(async (vaultArg, opts) => {
      const globalOpts = getGlobalOptions(program);
      const ctx = await createContext(globalOpts, opts, true, true);
      const { output, config, provider, wallet, options } = ctx;

      const resolved = resolveVaultArg(vaultArg, config, opts, output);
      if (!resolved) process.exit(1);

      const idlPath = findIdlPath();
      if (!idlPath) {
        output.error("IDL not found. Run anchor build first.");
        process.exit(1);
      }

      const navOracle = new PublicKey(opts.navOracle);
      const feeCollector = new PublicKey(opts.feeCollector);

      try {
        const idl = loadIdl(idlPath);
        const prog = new Program(idl as any, provider);
        const vault = await CreditVault.load(
          prog,
          resolved.assetMint,
          resolved.vaultId,
        );

        output.info(`Vault: ${vaultArg}`);
        output.info("Collecting management fee based on NAV.");

        if (options.dryRun) {
          output.success("Dry run complete.");
          return;
        }

        if (!options.yes) {
          const confirmed = await output.confirm("Proceed?");
          if (!confirmed) {
            output.warn("Aborted.");
            return;
          }
        }

        const spinner = output.spinner("Sending transaction...");
        spinner.start();

        // Find the fee_config PDA
        const [feeConfigAddress] = PublicKey.findProgramAddressSync(
          [Buffer.from("fee_config"), vault.vault.toBuffer()],
          prog.programId
        );

        const sig = await vault.collectManagementFee(
          wallet.publicKey,
          feeCollector,
          navOracle,
          feeConfigAddress,
          vault.sharesMint
        );

        spinner.succeed("Transaction confirmed");
        output.success("Management fee collected successfully.");
        output.info(`Signature: ${sig}`);

        if (globalOpts.output === "json") {
          output.json({
            success: true,
            signature: sig,
            vault: vaultArg,
            operation: "collect-management-fee",
          });
        }
      } catch (error) {
        output.error(
          `Collect management fee failed: ${error instanceof Error ? error.message : String(error)}`,
        );
        process.exit(1);
      }
    });
}
