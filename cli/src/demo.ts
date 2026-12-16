import * as fs from "fs";
import * as crypto from "crypto";
import {
  rpc,
  Contract,
  TransactionBuilder,
  Networks,
  BASE_FEE,
  Keypair,
  Operation,
  Asset,
  Address,
  nativeToScVal,
  scValToNative,
  xdr,
} from "@stellar/stellar-sdk";

const RPC_URL = process.env.STELLAR_RPC_URL ?? "https://soroban-testnet.stellar.org";
const PASSPHRASE = Networks.TESTNET;
const server = new rpc.Server(RPC_URL);
const XLM = 10_000_000n; // stroops per XLM (7 decimals)

async function friendbot(pub: string) {
  const res = await fetch(`https://friendbot.stellar.org?addr=${encodeURIComponent(pub)}`);
  if (!res.ok) throw new Error(`Friendbot failed for ${pub}: ${res.status}`);
}

async function submit(tx: any, signer: Keypair) {
  const sim = await server.simulateTransaction(tx);
  if (rpc.Api.isSimulationError(sim)) throw new Error(`Simulation error: ${sim.error}`);
  const prepared = rpc.assembleTransaction(tx, sim).build();
  prepared.sign(signer);
  const sent = await server.sendTransaction(prepared);
  if (sent.status === "ERROR") throw new Error(`Send error: ${JSON.stringify(sent.errorResult)}`);
  let got = await server.getTransaction(sent.hash);
  while (got.status === "NOT_FOUND") {
    await new Promise((r) => setTimeout(r, 2000));
    got = await server.getTransaction(sent.hash);
  }
  if (got.status !== "SUCCESS") throw new Error(`Tx failed ${sent.hash}: ${got.status}`);
  return { hash: sent.hash, result: got.returnValue ? scValToNative(got.returnValue) : null, raw: got };
}

async function invoke(source: Keypair, contractId: string, method: string, args: xdr.ScVal[]) {
  const account = await server.getAccount(source.publicKey());
  const contract = new Contract(contractId);
  const tx = new TransactionBuilder(account, { fee: BASE_FEE, networkPassphrase: PASSPHRASE })
    .addOperation(contract.call(method, ...args))
    .setTimeout(120)
    .build();
  return submit(tx, source);
}

const addr = (a: string) => new Address(a).toScVal();
const i128 = (n: bigint) => nativeToScVal(n, { type: "i128" });

async function main() {
  const wasmPath = process.argv[2];
  if (!wasmPath) throw new Error("Usage: npm run demo -- <path-to-spend_guard.wasm>");
  const wasm = fs.readFileSync(wasmPath);

  const owner = Keypair.random();
  const agent = Keypair.random();
  const recipient = Keypair.random();
  const stranger = Keypair.random();
  console.log("Owner:    ", owner.publicKey());
  console.log("Agent:    ", agent.publicKey());
  console.log("Recipient:", recipient.publicKey());
  for (const kp of [owner, agent, recipient, stranger]) await friendbot(kp.publicKey());
  console.log("Friendbot funded all accounts (testnet).");

  // Upload WASM
  let account = await server.getAccount(owner.publicKey());
  let tx = new TransactionBuilder(account, { fee: BASE_FEE, networkPassphrase: PASSPHRASE })
    .addOperation(Operation.uploadContractWasm({ wasm }))
    .setTimeout(120)
    .build();
  const upload = await submit(tx, owner);
  const wasmHash = Buffer.isBuffer(upload.result) ? upload.result : Buffer.from(upload.result as any);
  console.log("WASM uploaded, tx:", upload.hash);

  // Create contract instance
  account = await server.getAccount(owner.publicKey());
  tx = new TransactionBuilder(account, { fee: BASE_FEE, networkPassphrase: PASSPHRASE })
    .addOperation(
      Operation.createCustomContract({
        address: new Address(owner.publicKey()),
        wasmHash,
        salt: crypto.randomBytes(32),
      })
    )
    .setTimeout(120)
    .build();
  const created = await submit(tx, owner);
  const contractId = typeof created.result === "string" ? created.result : Address.fromScVal((created.raw as any).returnValue).toString();
  console.log("Contract ID:", contractId);
  console.log("Create tx:  ", created.hash);

  const tokenId = Asset.native().contractId(PASSPHRASE);
  const expiry = BigInt(Math.floor(Date.now() / 1000) + 7 * 86_400);
  const init = await invoke(owner, contractId, "initialize", [
    addr(owner.publicKey()),
    addr(agent.publicKey()),
    addr(tokenId),
    i128(10n * XLM),
    i128(25n * XLM),
    nativeToScVal(expiry, { type: "u64" }),
  ]);
  console.log("Initialize tx:", init.hash, "(per-tx 10 XLM, daily 25 XLM)");

  const allow = await invoke(owner, contractId, "set_allowlist", [addr(recipient.publicKey()), nativeToScVal(true)]);
  console.log("Allowlist tx:", allow.hash);

  // Fund the guard with 20 XLM via the native SAC transfer.
  const fund = await invoke(owner, tokenId, "transfer", [addr(owner.publicKey()), addr(contractId), i128(20n * XLM)]);
  console.log("Fund guard 20 XLM tx:", fund.hash);

  const memo = nativeToScVal(crypto.createHash("sha256").update("orbit-spend-guard-demo").digest());
  const spend = await invoke(agent, contractId, "spend", [addr(recipient.publicKey()), i128(6n * XLM), memo]);
  console.log("SPEND OK 6 XLM tx:", spend.hash, "remaining today (stroops):", spend.result?.toString());

  for (const [label, to, amount] of [
    ["REJECTED per-tx limit (11 XLM)", recipient.publicKey(), 11n * XLM],
    ["REJECTED not allowlisted (1 XLM to stranger)", stranger.publicKey(), 1n * XLM],
  ] as const) {
    try {
      const r = await invoke(agent, contractId, "spend", [addr(to), i128(amount), memo]);
      console.log(label, "UNEXPECTEDLY SUCCEEDED", r.hash);
    } catch (e: any) {
      console.log(label, "as expected:", String(e.message).slice(0, 160));
    }
  }

  const remaining = await invoke(agent, contractId, "remaining_today", []);
  console.log("Remaining today (stroops):", remaining.result?.toString());
  console.log("\nExplorer: https://stellar.expert/explorer/testnet/contract/" + contractId);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
