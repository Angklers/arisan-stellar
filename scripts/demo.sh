#!/usr/bin/env bash
# Arisan on Stellar — full testnet demo cycle.
# Creates/funds throwaway testnet identities (friendbot), deploys the
# contract with native XLM SAC, runs 3 members x 3 rounds with Bob
# missing round 2, and prints contract ID + tx hashes.
# Secret keys stay in the local stellar CLI config (~/.config/stellar),
# never in this repo.
set -euo pipefail
export PATH="$HOME/.cargo/bin:$HOME/workspace/tools/bin:$PATH"
cd "$(dirname "$0")/.."

NET=testnet
CONTRIBUTION=10000000   # 1 XLM in stroops
# Native XLM Stellar Asset Contract on testnet:
TOKEN=CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC

for name in arisan-admin arisan-alice arisan-bob arisan-carol; do
  if ! stellar keys address "$name" >/dev/null 2>&1; then
    stellar keys generate "$name" --network "$NET" >/dev/null
  fi
  addr=$(stellar keys address "$name")
  if ! curl -sf -m 15 "https://horizon-testnet.stellar.org/accounts/$addr" >/dev/null; then
    curl -sf -m 30 "https://friendbot.stellar.org/?addr=$addr" >/dev/null
    echo "funded $name"
  fi
done
ADMIN=$(stellar keys address arisan-admin)
ALICE=$(stellar keys address arisan-alice)
BOB=$(stellar keys address arisan-bob)
CAROL=$(stellar keys address arisan-carol)
echo "admin=$ADMIN"
echo "alice=$ALICE"
echo "bob=$BOB"
echo "carol=$CAROL"

stellar contract build >/dev/null
WASM=target/wasm32v1-none/release/arisan.wasm

echo "== deploy =="
DEPLOY_LOG=$(stellar contract deploy --wasm "$WASM" --source-account arisan-admin \
  --network "$NET" --alias arisan-stellar -- \
  --admin "$ADMIN" --token "$TOKEN" --contribution "$CONTRIBUTION" 2>&1)
echo "$DEPLOY_LOG"
CID=$(echo "$DEPLOY_LOG" | grep -oE 'C[A-Z2-7]{55}' | tail -1)
echo "CONTRACT_ID=$CID"

invoke() { # source fn [args...]
  local src=$1; shift
  stellar contract invoke --contract-id "$CID" --source-account "$src" \
    --network "$NET" --send=yes -- "$@" 2>&1
}
view() { # fn [args...]
  stellar contract invoke --contract-id "$CID" --source-account arisan-admin \
    --network "$NET" --send=no -- "$@" 2>/dev/null
}

echo "== join (Alice, Bob, Carol) =="
invoke arisan-alice join --member "$ALICE"
invoke arisan-bob   join --member "$BOB"
invoke arisan-carol join --member "$CAROL"

echo "== start =="
invoke arisan-admin start

echo "== round 1: all contribute, payout -> Alice =="
invoke arisan-alice contribute --member "$ALICE"
invoke arisan-bob   contribute --member "$BOB"
invoke arisan-carol contribute --member "$CAROL"
invoke arisan-admin payout

echo "== round 2: Bob misses, Alice+Carol contribute, close, payout -> Carol =="
invoke arisan-alice contribute --member "$ALICE"
invoke arisan-carol contribute --member "$CAROL"
invoke arisan-admin close_round
invoke arisan-admin payout

echo "== round 3: all contribute, payout -> Bob =="
invoke arisan-alice contribute --member "$ALICE"
invoke arisan-bob   contribute --member "$BOB"
invoke arisan-carol contribute --member "$CAROL"
invoke arisan-admin payout

echo "== final state =="
view get_state
echo "contract_balance_stroops=$(view balance)"
echo "status=$(view status)"
echo "CONTRACT_ID=$CID"
