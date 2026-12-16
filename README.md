# Orbit Spend Guard

**A spending guardrail for AI agents on Stellar.** Agents got wallets in 2026 — Orbit Spend Guard makes sure an agent can never drain one.

The owner funds a Soroban contract and sets a policy. The agent can only spend within that policy: per-transaction limit, daily limit, recipient allowlist, expiry, and an owner pause/revoke switch. Every spend and policy change emits an event.

Built for **Stellar Hacks: Full Orbit** (DoraHacks). Testnet only, zero cost, no real funds.

## Live testnet demo (verified)

- **Contract ID:** `CDAHHO4MN7ZUUGAVQR4Y6QV2MIVPGL45LZ6EOD4BDOGTTQ46CTP235BN`
- **Explorer:** https://stellar.expert/explorer/testnet/contract/CDAHHO4MN7ZUUGAVQR4Y6QV2MIVPGL45LZ6EOD4BDOGTTQ46CTP235BN
- Policy: per-tx limit 10 XLM, daily limit 25 XLM, funded with 20 XLM (testnet)
- ✅ Spend 6 XLM to allowlisted recipient — tx `9b83a77d34484f583552b8b63d9a87ff62660834ac62accd4793d8499bdc85f2`, remaining today 19 XLM
- ❌ Spend 11 XLM rejected — `Error(Contract, #8)` PerTxLimitExceeded
- ❌ Spend 1 XLM to non-allowlisted stranger rejected — `Error(Contract, #7)` NotAllowlisted
- Full log: [`DEMO-TESTNET.log`](DEMO-TESTNET.log)

## Architecture

```
Owner ──initialize(policy)──▶ SpendGuard contract ◀──spend(to, amount, memo_hash)── AI Agent
Owner ──set_allowlist / pause / revoke──▶  │  checks: auth, revoked, paused, expiry,
                                           │  allowlist, per-tx limit, daily limit
                                           └──token.transfer──▶ Recipient
```

- `contracts/spend-guard/` — Soroban contract (Rust, soroban-sdk 30)
  - `initialize(owner, agent, token, per_tx_limit, daily_limit, expiry)`
  - `set_allowlist(recipient, allowed)` — owner only
  - `spend(to, amount, memo_hash)` — agent only; rejects over-limit, non-allowlisted, expired, paused, or revoked spends; returns remaining daily allowance
  - `pause()` / `unpause()` / `revoke()` — owner only; revoke is permanent
  - `policy()`, `remaining_today()`, `is_allowlisted(recipient)` — views
  - Events: `init`, `allow`, `paused`, `revoked`, `spend`
- `cli/` — TypeScript demo using `@stellar/stellar-sdk`: creates testnet accounts via Friendbot, uploads + deploys the contract, sets policy, funds it, runs 1 valid spend + 2 rejected spends, prints contract ID and tx hashes.

## Clone and run (< 10 minutes)

Prerequisites: Rust (rustup), [stellar-cli](https://developers.stellar.org/docs/tools/cli) v30+, Node.js 20+.

```bash
git clone <this-repo> && cd stellar-orbit-spend-guard

# 1. Unit tests (7 tests: limits, allowlist, pause/revoke, expiry, policy view)
cargo test

# 2. Build the contract WASM
stellar contract build

# 3. Run the full testnet demo (Friendbot-funded, zero cost)
cd cli && npm install
npm run demo -- ../target/wasm32v1-none/release/spend_guard.wasm
```

No secrets or env vars needed. The demo generates fresh testnet keypairs every run.

## Honest limitations

- **Testnet demo only.** Not audited; do not use with real funds on mainnet without a security review.
- Daily window is a UTC calendar day (`timestamp / 86400`), not a rolling 24 hours.
- One agent and one token per contract instance; multi-agent/multi-token would need a policy map.
- The owner is trusted: the owner can pause/revoke at any time and controls the allowlist.
- Funds left in the contract after expiry/revoke currently have no withdrawal path — a production version needs an owner `withdraw` function.
- Rejected spends fail at simulation, so they produce no on-chain transaction (by design: no fees wasted on invalid spends).

## AI disclosure

This project was built with AI assistance (code generation, tests, and documentation), reviewed and verified by running the unit tests and the live testnet demo above. Original work for Stellar Hacks: Full Orbit.

## License

MIT — see [LICENSE](LICENSE).
