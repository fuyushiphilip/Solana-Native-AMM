import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { Amm } from "../target/types/amm";
import {
  createAssociatedTokenAccount,
  createMint,
  getAccount,
  getAssociatedTokenAddress,
  mintTo,
} from "@solana/spl-token";
import { PublicKey, SystemProgram } from "@solana/web3.js";
import { assert } from "chai";

describe("amm", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);

  const program = anchor.workspace.Amm as Program<Amm>;
  const payer = (provider.wallet as anchor.Wallet).payer;

  let mintA: PublicKey;
  let mintB: PublicKey;
  let userAtaA: PublicKey;
  let userAtaB: PublicKey;
  let userLpAta: PublicKey;

  let poolPda: PublicKey;
  let lpMintPda: PublicKey;
  let vaultA: PublicKey;
  let vaultB: PublicKey;

  const initialA = 1_000_000_000; // 1,000 tokens @ 6 decimals
  const initialB = 2_000_000_000; // 2,000 tokens @ 6 decimals

  before(async () => {
    const connection = provider.connection;

    let mint0 = await createMint(connection, payer, payer.publicKey, null, 6);
    let mint1 = await createMint(connection, payer, payer.publicKey, null, 6);

    // Enforce mint ordering to match program constraint (mint_a < mint_b)
    if (mint0.toBuffer().compare(mint1.toBuffer()) < 0) {
      mintA = mint0;
      mintB = mint1;
    } else {
      mintA = mint1;
      mintB = mint0;
    }

    userAtaA = await createAssociatedTokenAccount(
      connection,
      payer,
      mintA,
      payer.publicKey,
    );
    userAtaB = await createAssociatedTokenAccount(
      connection,
      payer,
      mintB,
      payer.publicKey,
    );

    await mintTo(connection, payer, mintA, userAtaA, payer, initialA);
    await mintTo(connection, payer, mintB, userAtaB, payer, initialB);

    [poolPda] = PublicKey.findProgramAddressSync(
      [Buffer.from("pool"), mintA.toBuffer(), mintB.toBuffer()],
      program.programId,
    );
    [lpMintPda] = PublicKey.findProgramAddressSync(
      [Buffer.from("lp_mint"), poolPda.toBuffer()],
      program.programId,
    );
    [vaultA] = PublicKey.findProgramAddressSync(
      [Buffer.from("vault"), poolPda.toBuffer(), mintA.toBuffer()],
      program.programId,
    );
    [vaultB] = PublicKey.findProgramAddressSync(
      [Buffer.from("vault"), poolPda.toBuffer(), mintB.toBuffer()],
      program.programId,
    );

    userLpAta = await getAssociatedTokenAddress(lpMintPda, payer.publicKey);
  });

  it("initializes the pool", async () => {
    await program.methods
      .initializePool(30)
      .accounts({
        payer: payer.publicKey,
        mintA,
        mintB,
        pool: poolPda,
        lpMint: lpMintPda,
        vaultA,
        vaultB,
        tokenProgram: anchor.utils.token.TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
        rent: anchor.web3.SYSVAR_RENT_PUBKEY,
      })
      .signers([payer])
      .rpc();

    const pool = await program.account.pool.fetch(poolPda);
    assert.equal(pool.feeBps, 30);
    assert.equal(pool.reserveA.toNumber(), 0);
    assert.equal(pool.reserveB.toNumber(), 0);
  });

  it("adds liquidity", async () => {
    await program.methods
      .addLiquidity(
        new anchor.BN(500_000_000),
        new anchor.BN(1_000_000_000),
        new anchor.BN(1),
      )
      .accounts({
        user: payer.publicKey,
        pool: poolPda,
        vaultA,
        vaultB,
        lpMint: lpMintPda,
        userAtaA,
        userAtaB,
        userLpAta,
        associatedTokenProgram: anchor.utils.token.ASSOCIATED_PROGRAM_ID,
        tokenProgram: anchor.utils.token.TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .signers([payer])
      .rpc();

    const vaultAAccount = await getAccount(provider.connection, vaultA);
    const vaultBAccount = await getAccount(provider.connection, vaultB);
    assert.equal(Number(vaultAAccount.amount), 500_000_000);
    assert.equal(Number(vaultBAccount.amount), 1_000_000_000);
  });

  it("swaps A -> B", async () => {
    await program.methods
      .swap(new anchor.BN(100_000_000), new anchor.BN(1), true)
      .accounts({
        user: payer.publicKey,
        pool: poolPda,
        vaultA,
        vaultB,
        userAtaA,
        userAtaB,
        tokenProgram: anchor.utils.token.TOKEN_PROGRAM_ID,
      })
      .signers([payer])
      .rpc();

    const userB = await getAccount(provider.connection, userAtaB);
    assert.isTrue(Number(userB.amount) > 0);
  });

  it("removes liquidity", async () => {
    const lpAccount = await getAccount(provider.connection, userLpAta);
    const halfLp = lpAccount.amount / 2n;

    await program.methods
      .removeLiquidity(
        new anchor.BN(halfLp.toString()),
        new anchor.BN(1),
        new anchor.BN(1),
      )
      .accounts({
        user: payer.publicKey,
        pool: poolPda,
        vaultA,
        vaultB,
        lpMint: lpMintPda,
        userAtaA,
        userAtaB,
        userLpAta,
        tokenProgram: anchor.utils.token.TOKEN_PROGRAM_ID,
      })
      .signers([payer])
      .rpc();

    const vaultAAccount = await getAccount(provider.connection, vaultA);
    assert.isTrue(Number(vaultAAccount.amount) >= 0);
  });

  it("fails on slippage", async () => {
    try {
      await program.methods
        .swap(new anchor.BN(10_000_000), new anchor.BN(1_000_000_000), true)
        .accounts({
          user: payer.publicKey,
          pool: poolPda,
          vaultA,
          vaultB,
          userAtaA,
          userAtaB,
          tokenProgram: anchor.utils.token.TOKEN_PROGRAM_ID,
        })
        .signers([payer])
        .rpc();
      assert.fail("Expected slippage error");
    } catch (err) {
      assert.match(`${err}`, /Slippage exceeded/);
    }
  });
});
