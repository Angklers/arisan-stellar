// Arisan on Stellar — full testnet demo cycle via JS SDK.
// Identities are throwaway testnet keys in ~/.config/stellar/identity
// (created by scripts/demo.sh / stellar CLI, funded by friendbot).
// Secret material never leaves this machine and is never printed.
import fs from 'node:fs';
import bip39 from 'bip39';
import { derivePath } from 'ed25519-hd-key';
import {
  Keypair, rpc, TransactionBuilder, Networks, Operation, Address,
  nativeToScVal, scValToNative, xdr, hash,
} from '@stellar/stellar-sdk';

const RPC_URL = 'https://soroban-testnet.stellar.org';
const PASSPHRASE = Networks.TESTNET;
const TOKEN = 'CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC'; // native XLM SAC, testnet
const CONTRIBUTION = 10_000_000n; // 1 XLM in stroops
const server = new rpc.Server(RPC_URL);

function loadKeypair(name) {
  const toml = fs.readFileSync(`${process.env.HOME}/.config/stellar/identity/${name}.toml`, 'utf8');
  const phrase = toml.match(/seed_phrase\s*=\s*"([^"]+)"/)[1];
  const seed = bip39.mnemonicToSeedSync(phrase);
  const { key } = derivePath("m/44'/148'/0'", seed.toString('hex'));
  return Keypair.fromRawEd25519Seed(key);
}

const admin = loadKeypair('arisan-admin');
const alice = loadKeypair('arisan-alice');
const bob = loadKeypair('arisan-bob');
const carol = loadKeypair('arisan-carol');
for (const [n, kp] of [['admin', admin], ['alice', alice], ['bob', bob], ['carol', carol]])
  console.log(`${n}=${kp.publicKey()}`);

async function balanceXlm(pub) {
  const r = await fetch(`https://horizon-testnet.stellar.org/accounts/${pub}`);
  const j = await r.json();
  return j.balances.find(b => b.asset_type === 'native').balance;
}

async function send(source, op, label) {
  const account = await server.getAccount(source.publicKey());
  let tx = new TransactionBuilder(account, { fee: '1000000', networkPassphrase: PASSPHRASE })
    .addOperation(op).setTimeout(120).build();
  tx = await server.prepareTransaction(tx);
  tx.sign(source);
  const sent = await server.sendTransaction(tx);
  if (sent.status === 'ERROR') throw new Error(`${label}: send error ${JSON.stringify(sent.errorResult)}`);
  let res;
  for (let i = 0; i < 30; i++) {
    res = await server.getTransaction(sent.hash);
    if (res.status !== 'NOT_FOUND') break;
    await new Promise(r => setTimeout(r, 2000));
  }
  if (res.status !== 'SUCCESS') throw new Error(`${label}: tx ${sent.hash} status ${res.status}`);
  let retval = null;
  try { retval = scValToNative(res.returnValue); } catch {}
  console.log(`${label} tx=${sent.hash}${retval !== null && retval !== undefined ? ' -> ' + retval : ''}`);
  return { hash: sent.hash, retval };
}

const addr = kp => new Address(kp.publicKey()).toScVal();

// 1. Upload wasm
const wasm = fs.readFileSync(new URL('../target/wasm32v1-none/release/arisan.wasm', import.meta.url));
const wasmHash = hash(wasm);
await send(admin, Operation.uploadContractWasm({ wasm }), 'upload_wasm');
console.log(`wasm_hash=${wasmHash.toString('hex')}`);

// 2. Deploy with constructor
const deploy = await send(admin, Operation.createCustomContract({
  address: new Address(admin.publicKey()),
  wasmHash,
  constructorArgs: [
    addr(admin),
    new Address(TOKEN).toScVal(),
    nativeToScVal(CONTRIBUTION, { type: 'i128' }),
  ],
}), 'deploy');
const contractId = deploy.retval.toString();
console.log(`CONTRACT_ID=${contractId}`);

const call = (source, fn, args, label) => send(source, Operation.invokeContractFunction({
  contract: contractId, function: fn, args,
}), label);

console.log('balances_before', {
  alice: await balanceXlm(alice.publicKey()),
  bob: await balanceXlm(bob.publicKey()),
  carol: await balanceXlm(carol.publicKey()),
});

// 3. Join + start
await call(alice, 'join', [addr(alice)], 'join_alice');
await call(bob, 'join', [addr(bob)], 'join_bob');
await call(carol, 'join', [addr(carol)], 'join_carol');
await call(admin, 'start', [], 'start');

// 4. Round 1: all contribute -> Alice
await call(alice, 'contribute', [addr(alice)], 'r1_contribute_alice');
await call(bob, 'contribute', [addr(bob)], 'r1_contribute_bob');
await call(carol, 'contribute', [addr(carol)], 'r1_contribute_carol');
await call(admin, 'payout', [], 'r1_payout');

// 5. Round 2: Bob misses -> Carol
await call(alice, 'contribute', [addr(alice)], 'r2_contribute_alice');
await call(carol, 'contribute', [addr(carol)], 'r2_contribute_carol');
await call(admin, 'close_round', [], 'r2_close_round');
await call(admin, 'payout', [], 'r2_payout');

// 6. Round 3: all contribute -> Bob
await call(alice, 'contribute', [addr(alice)], 'r3_contribute_alice');
await call(bob, 'contribute', [addr(bob)], 'r3_contribute_bob');
await call(carol, 'contribute', [addr(carol)], 'r3_contribute_carol');
await call(admin, 'payout', [], 'r3_payout');

// 7. Final state (read-only simulate)
async function view(fn, args = []) {
  const account = await server.getAccount(admin.publicKey());
  const tx = new TransactionBuilder(account, { fee: '100', networkPassphrase: PASSPHRASE })
    .addOperation(Operation.invokeContractFunction({ contract: contractId, function: fn, args }))
    .setTimeout(60).build();
  const sim = await server.simulateTransaction(tx);
  return scValToNative(sim.result.retval);
}
const state = await view('get_state');
console.log('final_state', JSON.stringify(state, (k, v) => typeof v === 'bigint' ? v.toString() : v));
console.log('contract_balance_stroops=', (await view('balance')).toString());
console.log('balances_after', {
  alice: await balanceXlm(alice.publicKey()),
  bob: await balanceXlm(bob.publicKey()),
  carol: await balanceXlm(carol.publicKey()),
});
console.log(`CONTRACT_ID=${contractId}`);
