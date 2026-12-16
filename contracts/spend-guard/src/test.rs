#![cfg(test)]
use super::*;
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token, Address, BytesN, Env,
};

fn setup() -> (Env, SpendGuardClient<'static>, Address, Address, Address, Address) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_700_000_000);
    let owner = Address::generate(&env);
    let agent = Address::generate(&env);
    let recipient = Address::generate(&env);
    let token_admin = Address::generate(&env);
    let token_id = env.register_stellar_asset_contract_v2(token_admin.clone());
    let token_addr = token_id.address();
    let contract_id = env.register(SpendGuard, ());
    let client = SpendGuardClient::new(&env, &contract_id);
    client.initialize(
        &owner,
        &agent,
        &token_addr,
        &100_i128,
        &250_i128,
        &(1_700_000_000 + 86_400),
    );
    // Fund the guard contract with 1000 tokens.
    token::StellarAssetClient::new(&env, &token_addr).mint(&contract_id, &1000_i128);
    client.set_allowlist(&recipient, &true);
    (env, client, owner, agent, recipient, token_addr)
}

fn memo(env: &Env) -> BytesN<32> {
    BytesN::from_array(env, &[7u8; 32])
}

#[test]
fn spend_ok_and_remaining() {
    let (env, client, _o, _a, recipient, token_addr) = setup();
    let remaining = client.spend(&recipient, &60_i128, &memo(&env));
    assert_eq!(remaining, 190);
    assert_eq!(client.remaining_today(), 190);
    assert_eq!(token::Client::new(&env, &token_addr).balance(&recipient), 60);
}

#[test]
fn per_tx_limit_rejected() {
    let (env, client, _o, _a, recipient, _t) = setup();
    let res = client.try_spend(&recipient, &101_i128, &memo(&env));
    assert!(res.is_err());
}

#[test]
fn daily_limit_rejected() {
    let (env, client, _o, _a, recipient, _t) = setup();
    client.spend(&recipient, &100_i128, &memo(&env));
    client.spend(&recipient, &100_i128, &memo(&env));
    let res = client.try_spend(&recipient, &100_i128, &memo(&env));
    assert!(res.is_err());
    assert_eq!(client.remaining_today(), 50);
}

#[test]
fn allowlist_rejected() {
    let (env, client, _o, _a, _r, _t) = setup();
    let stranger = Address::generate(&env);
    let res = client.try_spend(&stranger, &10_i128, &memo(&env));
    assert!(res.is_err());
}

#[test]
fn pause_and_revoke_rejected() {
    let (env, client, _o, _a, recipient, _t) = setup();
    client.pause();
    assert!(client.try_spend(&recipient, &10_i128, &memo(&env)).is_err());
    client.unpause();
    client.spend(&recipient, &10_i128, &memo(&env));
    client.revoke();
    assert!(client.try_spend(&recipient, &10_i128, &memo(&env)).is_err());
    assert!(client.try_unpause().is_err());
}

#[test]
fn expiry_rejected() {
    let (env, client, _o, _a, recipient, _t) = setup();
    env.ledger().set_timestamp(1_700_000_000 + 86_401);
    assert!(client.try_spend(&recipient, &10_i128, &memo(&env)).is_err());
}

#[test]
fn policy_view() {
    let (_env, client, owner, agent, recipient, _t) = setup();
    let p = client.policy();
    assert_eq!(p.owner, owner);
    assert_eq!(p.agent, agent);
    assert_eq!(p.per_tx_limit, 100);
    assert_eq!(p.daily_limit, 250);
    assert!(client.is_allowlisted(&recipient));
}
