#![no_std]
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, Address, BytesN, Env,
};

#[derive(Clone)]
#[contracttype]
pub enum DataKey {
    Owner,
    Agent,
    Token,
    PerTxLimit,
    DailyLimit,
    Expiry,
    Paused,
    Revoked,
    Allow(Address),
    DaySpent(u64),
}

#[derive(Clone)]
#[contracttype]
pub struct Policy {
    pub owner: Address,
    pub agent: Address,
    pub token: Address,
    pub per_tx_limit: i128,
    pub daily_limit: i128,
    pub expiry: u64,
    pub paused: bool,
    pub revoked: bool,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    Unauthorized = 3,
    Paused = 4,
    Revoked = 5,
    Expired = 6,
    NotAllowlisted = 7,
    PerTxLimitExceeded = 8,
    DailyLimitExceeded = 9,
    InvalidAmount = 10,
    InvalidLimit = 11,
}

#[contract]
pub struct SpendGuard;

#[contractimpl]
impl SpendGuard {
    pub fn initialize(
        env: Env,
        owner: Address,
        agent: Address,
        token: Address,
        per_tx_limit: i128,
        daily_limit: i128,
        expiry: u64,
    ) -> Result<(), Error> {
        if env.storage().instance().has(&DataKey::Owner) {
            return Err(Error::AlreadyInitialized);
        }
        if per_tx_limit <= 0 || daily_limit < per_tx_limit {
            return Err(Error::InvalidLimit);
        }
        owner.require_auth();
        let s = env.storage().instance();
        s.set(&DataKey::Owner, &owner);
        s.set(&DataKey::Agent, &agent);
        s.set(&DataKey::Token, &token);
        s.set(&DataKey::PerTxLimit, &per_tx_limit);
        s.set(&DataKey::DailyLimit, &daily_limit);
        s.set(&DataKey::Expiry, &expiry);
        s.set(&DataKey::Paused, &false);
        s.set(&DataKey::Revoked, &false);
        env.events()
            .publish((symbol_short!("init"), owner), (agent, per_tx_limit, daily_limit, expiry));
        Ok(())
    }

    pub fn set_allowlist(env: Env, recipient: Address, allowed: bool) -> Result<(), Error> {
        Self::require_owner(&env)?;
        env.storage()
            .instance()
            .set(&DataKey::Allow(recipient.clone()), &allowed);
        env.events()
            .publish((symbol_short!("allow"), recipient), allowed);
        Ok(())
    }

    pub fn pause(env: Env) -> Result<(), Error> {
        Self::require_owner(&env)?;
        env.storage().instance().set(&DataKey::Paused, &true);
        env.events().publish((symbol_short!("paused"),), true);
        Ok(())
    }

    pub fn unpause(env: Env) -> Result<(), Error> {
        Self::require_owner(&env)?;
        if Self::get_bool(&env, &DataKey::Revoked) {
            return Err(Error::Revoked);
        }
        env.storage().instance().set(&DataKey::Paused, &false);
        env.events().publish((symbol_short!("paused"),), false);
        Ok(())
    }

    /// Permanently revoke the agent. Cannot be undone.
    pub fn revoke(env: Env) -> Result<(), Error> {
        Self::require_owner(&env)?;
        env.storage().instance().set(&DataKey::Revoked, &true);
        env.storage().instance().set(&DataKey::Paused, &true);
        env.events().publish((symbol_short!("revoked"),), true);
        Ok(())
    }

    pub fn spend(env: Env, to: Address, amount: i128, memo_hash: BytesN<32>) -> Result<i128, Error> {
        let s = env.storage().instance();
        let agent: Address = s.get(&DataKey::Agent).ok_or(Error::NotInitialized)?;
        agent.require_auth();

        if amount <= 0 {
            return Err(Error::InvalidAmount);
        }
        if Self::get_bool(&env, &DataKey::Revoked) {
            return Err(Error::Revoked);
        }
        if Self::get_bool(&env, &DataKey::Paused) {
            return Err(Error::Paused);
        }
        let expiry: u64 = s.get(&DataKey::Expiry).unwrap_or(0);
        if env.ledger().timestamp() > expiry {
            return Err(Error::Expired);
        }
        let allowed: bool = s.get(&DataKey::Allow(to.clone())).unwrap_or(false);
        if !allowed {
            return Err(Error::NotAllowlisted);
        }
        let per_tx: i128 = s.get(&DataKey::PerTxLimit).unwrap_or(0);
        if amount > per_tx {
            return Err(Error::PerTxLimitExceeded);
        }
        let daily: i128 = s.get(&DataKey::DailyLimit).unwrap_or(0);
        let day = env.ledger().timestamp() / 86_400;
        let spent: i128 = s.get(&DataKey::DaySpent(day)).unwrap_or(0);
        if spent + amount > daily {
            return Err(Error::DailyLimitExceeded);
        }

        let token_addr: Address = s.get(&DataKey::Token).ok_or(Error::NotInitialized)?;
        let contract_addr = env.current_contract_address();
        token::Client::new(&env, &token_addr).transfer(&contract_addr, &to, &amount);

        let new_spent = spent + amount;
        s.set(&DataKey::DaySpent(day), &new_spent);
        env.events().publish(
            (symbol_short!("spend"), to),
            (amount, memo_hash, daily - new_spent),
        );
        Ok(daily - new_spent)
    }

    pub fn policy(env: Env) -> Result<Policy, Error> {
        let s = env.storage().instance();
        Ok(Policy {
            owner: s.get(&DataKey::Owner).ok_or(Error::NotInitialized)?,
            agent: s.get(&DataKey::Agent).ok_or(Error::NotInitialized)?,
            token: s.get(&DataKey::Token).ok_or(Error::NotInitialized)?,
            per_tx_limit: s.get(&DataKey::PerTxLimit).unwrap_or(0),
            daily_limit: s.get(&DataKey::DailyLimit).unwrap_or(0),
            expiry: s.get(&DataKey::Expiry).unwrap_or(0),
            paused: Self::get_bool(&env, &DataKey::Paused),
            revoked: Self::get_bool(&env, &DataKey::Revoked),
        })
    }

    pub fn remaining_today(env: Env) -> i128 {
        let s = env.storage().instance();
        let daily: i128 = s.get(&DataKey::DailyLimit).unwrap_or(0);
        let day = env.ledger().timestamp() / 86_400;
        let spent: i128 = s.get(&DataKey::DaySpent(day)).unwrap_or(0);
        if daily > spent { daily - spent } else { 0 }
    }

    pub fn is_allowlisted(env: Env, recipient: Address) -> bool {
        env.storage()
            .instance()
            .get(&DataKey::Allow(recipient))
            .unwrap_or(false)
    }

    fn require_owner(env: &Env) -> Result<Address, Error> {
        let owner: Address = env
            .storage()
            .instance()
            .get(&DataKey::Owner)
            .ok_or(Error::NotInitialized)?;
        owner.require_auth();
        Ok(owner)
    }

    fn get_bool(env: &Env, key: &DataKey) -> bool {
        env.storage().instance().get(key).unwrap_or(false)
    }
}

mod test;
