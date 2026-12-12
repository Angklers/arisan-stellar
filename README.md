# Arisan on Stellar

A rotating savings circle (**arisan**) on Stellar, where no organizer ever
holds the money. Members contribute a fixed amount of native XLM each round
into a Soroban contract; the pot pays out in join order; a recipient who
missed the round is skipped in favour of the next contributing member; and
nobody is ejected — the skipped member keeps their place for later rounds.

Built for **Stellar Hacks: Full Orbit** (Payments & Money) on DoraHacks.

- **Live demo:** https://arisan-stellar.vercel.app
- **Demo video (85s):** https://raw.githubusercontent.com/Angklers/arisan-stellar/main/out/demo.mp4

## How it works

1. The admin deploys the contract with a fixed contribution (stroops per
   member per round; 1 XLM = 10,000,000 stroops).
2. Members `join` while the circle is Open. **Join order is payout order.**
3. The admin `start`s the circle (minimum 2 members), locking membership.
4. Each round, every member `contribute`s the fixed amount. Native XLM moves
   through the Stellar Asset Contract (SAC) into the contract.
5. Anyone can crank `payout()` once everyone contributed, or after the admin
   `close_round`s the contribution window. The recipient is the first member
   in join order who has not received yet **and** contributed this round — so
   a scheduled recipient who missed is passed over, not ejected, and can
   still receive in a later round.
6. The full pot (whatever was actually contributed that round) is paid out,
   so the contract balance returns to exactly 0 after every payout. After
   the last member receives, the circle is `Finished`.

Example (3 members, 1 XLM/round): Round 1 all contribute, Alice receives 3.
Round 2 Bob misses, Alice + Carol contribute, the pot of 2 passes to Carol.
Round 3 all contribute, Bob receives 3. Final balance: 0.

> Note: `close_round` is an admin action for demo pacing. A production
> version would use a ledger-time deadline instead of an admin closing the
> window.

## Repository layout

```
contracts/arisan/   Soroban contract (Rust) + unit tests
web/                static read-only demo UI (no build step)
scripts/            demo.sh (identities+build) + demo.mjs (deploy+cycle)
```

## Setup

- Rust (stable) with the `wasm32v1-none` target:
  `rustup target add wasm32v1-none`
- [Stellar CLI](https://developers.stellar.org/docs/tools/cli) 30.x
  (prebuilt binary recommended)
- `soroban-sdk` is pinned to `30` in `contracts/arisan/Cargo.toml` to match
  the current testnet/mainnet protocol.

## Run the tests

```bash
export CARGO_BUILD_JOBS=2   # optional, for low-RAM machines
cargo test
```

Tests cover: happy path 3 members × 3 rounds, missed-round skip (Bob misses
round 2, Carol receives, Bob still receives round 3), double contribution
rejection, non-member rejection, double payout / late join rejection, and a
final contract balance of exactly 0.

## Build the contract

```bash
stellar contract build
# or: cargo build --target wasm32v1-none --release
```

## Testnet deployment (live)

Deployed and demoed on Stellar testnet, 2026-12-12. Full 3-member cycle
with Bob missing round 2: pot passed to Carol, Bob still received in
round 3, final contract balance exactly 0.

- **Contract ID:** `CBXV4MZTXPV4IPRVEXXT72OMOHYKNV5XVMMFSNWSQAHEQI6KMZP4WJAA`
  ([explorer](https://stellar.expert/explorer/testnet/contract/CBXV4MZTXPV4IPRVEXXT72OMOHYKNV5XVMMFSNWSQAHEQI6KMZP4WJAA))
- Deploy tx: `e0a172c0e5cbf0255d761be83e5806307eb8f7b903b9ae5cf4981d08d4b542d2`
- R1 payout → Alice: `19872275f8941401f52d5e95bf0a288f647016410c4d58820a46fd224ca73259`
- R2 payout → Carol (Bob missed): `dc0a2081a2c5f048158e4b7cb4f886ff85f82e62d7b3fb36c411ee130f7c3b84`
- R3 payout → Bob: `20a07907033911c66ead71c26520c1b943b56fe3632e1e71bafcc87f375fb34a`

Reproduce the whole cycle (friendbot-funded throwaway accounts):

```bash
scripts/demo.sh                 # identities + contract build
cd scripts && npm install && node demo.mjs   # deploy + 3-round demo
```

## Demo UI

`web/index.html` is a single static file (no build step, Vercel-ready as-is).
It reads the live circle state from the Soroban testnet RPC (`get_state`
simulation: status, round, contribution, balance, members, who received)
and links every demo payout to the explorer. No wallet is required; an
optional Freighter connect only displays your address and never signs.

```bash
python3 -m http.server --directory web   # then open http://localhost:8000
```

Repository: https://github.com/Angklers/arisan-stellar

## What was built during the hackathon

Everything in this repository — the Soroban contract, tests, demo UI, and
demo script — was written during Stellar Hacks: Full Orbit (December 2026).

**Prior-work disclosure:** the arisan mechanic itself is not new. I previously
built the same rotating-savings concept on other chains for other hackathons
(`arisan-aevum` on Aevum testnet, `arisan-gno` on Gno.land). This project is a
fresh Stellar/Soroban implementation of that mechanic; only the new work in
this repository is submitted for judging.
