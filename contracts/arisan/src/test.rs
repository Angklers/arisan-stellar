use super::*;
use soroban_sdk::{testutils::Address as _, token, Address, Env};

const XLM: i128 = 10_000_000; // stroops per XLM
const CONTRIB: i128 = XLM; // 1 XLM per member per round

struct Setup {
    env: Env,
    client: ArisanContractClient<'static>,
    token: Address,
    alice: Address,
    bob: Address,
    carol: Address,
}

fn setup() -> Setup {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(admin.clone());
    let token = sac.address();
    let contract_id = env.register(
        ArisanContract,
        (admin.clone(), token.clone(), CONTRIB),
    );
    let client = ArisanContractClient::new(&env, &contract_id);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);
    let asset = token::StellarAssetClient::new(&env, &token);
    for m in [&alice, &bob, &carol] {
        asset.mint(m, &(10 * XLM));
    }
    Setup {
        env,
        client,
        token,
        alice,
        bob,
        carol,
    }
}

fn balance(s: &Setup, who: &Address) -> i128 {
    token::TokenClient::new(&s.env, &s.token).balance(who)
}

fn join_all_and_start(s: &Setup) {
    s.client.join(&s.alice);
    s.client.join(&s.bob);
    s.client.join(&s.carol);
    s.client.start();
    assert_eq!(s.client.round(), 1);
    assert_eq!(s.client.status(), Status::Active);
}

#[test]
fn happy_path_three_members_three_rounds() {
    let s = setup();
    join_all_and_start(&s);

    // Round 1: everyone contributes, Alice (first in join order) receives.
    s.client.contribute(&s.alice);
    s.client.contribute(&s.bob);
    s.client.contribute(&s.carol);
    assert_eq!(s.client.balance(), 3 * XLM);
    assert_eq!(s.client.payout(), s.alice);
    assert_eq!(s.client.balance(), 0);
    assert_eq!(balance(&s, &s.alice), 12 * XLM); // 10 - 1 + 3

    // Round 2: Bob receives.
    s.client.contribute(&s.alice);
    s.client.contribute(&s.bob);
    s.client.contribute(&s.carol);
    assert_eq!(s.client.payout(), s.bob);
    assert_eq!(s.client.balance(), 0);

    // Round 3: Carol receives, circle finishes exactly empty.
    s.client.contribute(&s.alice);
    s.client.contribute(&s.bob);
    s.client.contribute(&s.carol);
    assert_eq!(s.client.payout(), s.carol);
    assert_eq!(s.client.status(), Status::Finished);
    assert_eq!(s.client.balance(), 0);
    for m in [&s.alice, &s.bob, &s.carol] {
        assert_eq!(balance(&s, m), 10 * XLM); // paid 3, received 3
        assert!(s.client.has_received(m));
    }
}

#[test]
fn missed_round_skips_to_next_contributor_nobody_ejected() {
    let s = setup();
    join_all_and_start(&s);

    // Round 1: all contribute, Alice receives 3.
    s.client.contribute(&s.alice);
    s.client.contribute(&s.bob);
    s.client.contribute(&s.carol);
    assert_eq!(s.client.payout(), s.alice);

    // Round 2: Bob (scheduled recipient) misses. Admin closes the round,
    // pot of 2 passes to Carol, the next contributing member.
    s.client.contribute(&s.alice);
    s.client.contribute(&s.carol);
    // Payout is locked while the window is still open.
    assert!(s.client.try_payout().is_err());
    s.client.close_round();
    assert_eq!(s.client.payout(), s.carol);
    assert_eq!(s.client.balance(), 0);
    assert!(!s.client.has_received(&s.bob));

    // Round 3: Bob is not ejected — all contribute, Bob receives 3.
    s.client.contribute(&s.alice);
    s.client.contribute(&s.bob);
    s.client.contribute(&s.carol);
    assert_eq!(s.client.payout(), s.bob);
    assert_eq!(s.client.status(), Status::Finished);
    assert_eq!(s.client.balance(), 0);

    // Totals: Alice paid 3 got 3; Bob paid 2 got 3; Carol paid 3 got 2.
    assert_eq!(balance(&s, &s.alice), 10 * XLM);
    assert_eq!(balance(&s, &s.bob), 11 * XLM);
    assert_eq!(balance(&s, &s.carol), 9 * XLM);
}

#[test]
fn double_contribution_rejected() {
    let s = setup();
    join_all_and_start(&s);
    s.client.contribute(&s.alice);
    assert!(s.client.try_contribute(&s.alice).is_err());
    assert_eq!(s.client.balance(), XLM); // only counted once
}

#[test]
fn non_member_contribution_rejected() {
    let s = setup();
    join_all_and_start(&s);
    let outsider = Address::generate(&s.env);
    token::StellarAssetClient::new(&s.env, &s.token).mint(&outsider, &(10 * XLM));
    assert!(s.client.try_contribute(&outsider).is_err());
    assert_eq!(s.client.balance(), 0);
}

#[test]
fn double_payout_and_rejoin_after_start_rejected() {
    let s = setup();
    join_all_and_start(&s);
    // Re-join / late join after start is rejected.
    assert!(s.client.try_join(&s.alice).is_err());
    let late = Address::generate(&s.env);
    assert!(s.client.try_join(&late).is_err());

    s.client.contribute(&s.alice);
    s.client.contribute(&s.bob);
    s.client.contribute(&s.carol);
    assert_eq!(s.client.payout(), s.alice);
    // Second payout in the new round is locked: nobody contributed yet.
    assert!(s.client.try_payout().is_err());
    assert_eq!(balance(&s, &s.alice), 12 * XLM); // paid exactly once
}

#[test]
fn duplicate_join_and_too_few_members_rejected() {
    let s = setup();
    s.client.join(&s.alice);
    assert!(s.client.try_join(&s.alice).is_err());
    assert!(s.client.try_start().is_err()); // only 1 member
}
