//! Arisan on Stellar — a rotating savings circle (arisan) as a Soroban
//! contract. No organizer ever holds the money: members contribute a fixed
//! amount of native XLM (via the Stellar Asset Contract) each round, the pot
//! pays out in join order, a recipient who missed the round is skipped in
//! favour of the next contributing member, and nobody is ejected — the
//! skipped member keeps their place for later rounds.

#![no_std]

use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, Address, Env, Map,
    Symbol, Vec,
};

const JOIN: Symbol = symbol_short!("join");
const START: Symbol = symbol_short!("start");
const CONTRIB: Symbol = symbol_short!("contrib");
const PAYOUT: Symbol = symbol_short!("payout");
const FINISH: Symbol = symbol_short!("finish");

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    NotOpen = 1,
    AlreadyMember = 2,
    NotActive = 3,
    TooFewMembers = 4,
    NotMember = 5,
    AlreadyContributed = 6,
    RoundStillOpen = 7,
    RoundClosed = 8,
    NoEligibleRecipient = 9,
    InvalidContribution = 10,
    AlreadyFinished = 11,
}

#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Open = 0,
    Active = 1,
    Finished = 2,
}

#[contracttype]
#[derive(Clone)]
pub enum DataKey {
    Admin,
    Token,
    Contribution,
    Members,
    Round,
    Status,
    RoundClosed,
    PaidThisRound,
    Received,
    ReceivedCount,
}

/// Snapshot of the circle state, returned by `get_state`.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CircleState {
    pub admin: Address,
    pub token: Address,
    pub contribution: i128,
    pub members: Vec<Address>,
    pub round: u32,
    pub status: Status,
    pub round_closed: bool,
    pub balance: i128,
}

#[contract]
pub struct ArisanContract;

#[contractimpl]
impl ArisanContract {
    /// Deploy-time init. `token` is the native XLM Stellar Asset Contract
    /// address; `contribution` is stroops per member per round
    /// (1 XLM = 10_000_000 stroops).
    pub fn __constructor(
        env: Env,
        admin: Address,
        token: Address,
        contribution: i128,
    ) -> Result<(), Error> {
        if contribution <= 0 {
            return Err(Error::InvalidContribution);
        }
        let s = env.storage().instance();
        s.set(&DataKey::Admin, &admin);
        s.set(&DataKey::Token, &token);
        s.set(&DataKey::Contribution, &contribution);
        s.set(&DataKey::Members, &Vec::<Address>::new(&env));
        s.set(&DataKey::Round, &0u32);
        s.set(&DataKey::Status, &Status::Open);
        s.set(&DataKey::RoundClosed, &false);
        s.set(&DataKey::PaidThisRound, &Map::<Address, bool>::new(&env));
        s.set(&DataKey::Received, &Map::<Address, bool>::new(&env));
        s.set(&DataKey::ReceivedCount, &0u32);
        Ok(())
    }

    /// Join the circle while it is Open. Join order is payout order.
    pub fn join(env: Env, member: Address) -> Result<(), Error> {
        member.require_auth();
        if Self::status(env.clone()) != Status::Open {
            return Err(Error::NotOpen);
        }
        let mut members = Self::members(env.clone());
        if members.contains(&member) {
            return Err(Error::AlreadyMember);
        }
        members.push_back(member.clone());
        env.storage().instance().set(&DataKey::Members, &members);
        env.events().publish((JOIN, member), members.len());
        Ok(())
    }

    /// Admin locks membership and opens round 1. Needs at least 2 members.
    pub fn start(env: Env) -> Result<(), Error> {
        Self::admin(&env).require_auth();
        if Self::status(env.clone()) != Status::Open {
            return Err(Error::NotOpen);
        }
        if Self::members(env.clone()).len() < 2 {
            return Err(Error::TooFewMembers);
        }
        let s = env.storage().instance();
        s.set(&DataKey::Status, &Status::Active);
        s.set(&DataKey::Round, &1u32);
        env.events()
            .publish((START,), Self::members(env.clone()).len());
        Ok(())
    }

    /// Contribute this round's fixed amount. Once per member per round.
    pub fn contribute(env: Env, member: Address) -> Result<(), Error> {
        member.require_auth();
        if Self::status(env.clone()) == Status::Finished {
            return Err(Error::AlreadyFinished);
        }
        if Self::status(env.clone()) != Status::Active {
            return Err(Error::NotActive);
        }
        if Self::round_closed(&env) {
            return Err(Error::RoundClosed);
        }
        if !Self::members(env.clone()).contains(&member) {
            return Err(Error::NotMember);
        }
        let mut paid = Self::paid_this_round(&env);
        if paid.get(member.clone()).unwrap_or(false) {
            return Err(Error::AlreadyContributed);
        }
        let contribution = Self::contribution(env.clone());
        token::TokenClient::new(&env, &Self::token(&env)).transfer(
            &member,
            &env.current_contract_address(),
            &contribution,
        );
        paid.set(member.clone(), true);
        env.storage()
            .instance()
            .set(&DataKey::PaidThisRound, &paid);
        env.events()
            .publish((CONTRIB, member), (Self::round(env.clone()), contribution));
        Ok(())
    }

    /// Admin ends the contribution window early (demo pacing). On mainnet
    /// this would be a ledger-time deadline instead — see README.
    pub fn close_round(env: Env) -> Result<(), Error> {
        Self::admin(&env).require_auth();
        if Self::status(env.clone()) != Status::Active {
            return Err(Error::NotActive);
        }
        env.storage()
            .instance()
            .set(&DataKey::RoundClosed, &true);
        Ok(())
    }

    /// Admin reopens a closed round, e.g. if every not-yet-paid member
    /// missed and no eligible recipient exists, so late contributions can
    /// still unlock the payout instead of stranding the pot.
    pub fn reopen_round(env: Env) -> Result<(), Error> {
        Self::admin(&env).require_auth();
        if Self::status(env.clone()) != Status::Active {
            return Err(Error::NotActive);
        }
        env.storage()
            .instance()
            .set(&DataKey::RoundClosed, &false);
        Ok(())
    }

    /// Permissionless payout crank. Unlocks when every member contributed
    /// or the admin closed the round. Recipient is the first member in join
    /// order who has not received yet AND contributed this round; a
    /// scheduled recipient who missed is skipped (not ejected) and keeps
    /// their place for later rounds. The full pot (whatever was actually
    /// contributed this round) is transferred, so the contract balance
    /// returns to exactly 0 after every payout, including the last.
    pub fn payout(env: Env) -> Result<Address, Error> {
        if Self::status(env.clone()) == Status::Finished {
            return Err(Error::AlreadyFinished);
        }
        if Self::status(env.clone()) != Status::Active {
            return Err(Error::NotActive);
        }
        let members = Self::members(env.clone());
        let paid = Self::paid_this_round(&env);
        let all_paid = members
            .iter()
            .all(|m| paid.get(m.clone()).unwrap_or(false));
        if !all_paid && !Self::round_closed(&env) {
            return Err(Error::RoundStillOpen);
        }
        let mut received = Self::received(&env);
        let mut recipient: Option<Address> = None;
        for m in members.iter() {
            if !received.get(m.clone()).unwrap_or(false)
                && paid.get(m.clone()).unwrap_or(false)
            {
                recipient = Some(m.clone());
                break;
            }
        }
        let recipient = recipient.ok_or(Error::NoEligibleRecipient)?;

        let token_client = token::TokenClient::new(&env, &Self::token(&env));
        let pot = token_client.balance(&env.current_contract_address());
        if pot > 0 {
            token_client.transfer(&env.current_contract_address(), &recipient, &pot);
        }

        received.set(recipient.clone(), true);
        let received_count = Self::received_count(&env) + 1;
        let s = env.storage().instance();
        s.set(&DataKey::Received, &received);
        s.set(&DataKey::ReceivedCount, &received_count);
        s.set(&DataKey::PaidThisRound, &Map::<Address, bool>::new(&env));
        s.set(&DataKey::RoundClosed, &false);
        let round = Self::round(env.clone());
        env.events()
            .publish((PAYOUT, recipient.clone()), (round, pot));

        if received_count >= members.len() {
            s.set(&DataKey::Status, &Status::Finished);
            env.events().publish((FINISH,), received_count);
        } else {
            s.set(&DataKey::Round, &(round + 1));
        }
        Ok(recipient)
    }

    // ---- Views ----

    pub fn get_state(env: Env) -> CircleState {
        CircleState {
            admin: Self::admin(&env),
            token: Self::token(&env),
            contribution: Self::contribution(env.clone()),
            members: Self::members(env.clone()),
            round: Self::round(env.clone()),
            status: Self::status(env.clone()),
            round_closed: Self::round_closed(&env),
            balance: Self::balance(env.clone()),
        }
    }

    pub fn members(env: Env) -> Vec<Address> {
        env.storage()
            .instance()
            .get(&DataKey::Members)
            .unwrap_or_else(|| Vec::new(&env))
    }

    pub fn round(env: Env) -> u32 {
        env.storage().instance().get(&DataKey::Round).unwrap_or(0)
    }

    pub fn status(env: Env) -> Status {
        env.storage()
            .instance()
            .get(&DataKey::Status)
            .unwrap_or(Status::Open)
    }

    pub fn contribution(env: Env) -> i128 {
        env.storage()
            .instance()
            .get(&DataKey::Contribution)
            .unwrap_or(0)
    }

    pub fn balance(env: Env) -> i128 {
        token::TokenClient::new(&env, &Self::token(&env))
            .balance(&env.current_contract_address())
    }

    pub fn has_received(env: Env, member: Address) -> bool {
        Self::received(&env).get(member).unwrap_or(false)
    }

    pub fn has_contributed(env: Env, member: Address) -> bool {
        Self::paid_this_round(&env).get(member).unwrap_or(false)
    }

    // ---- Internal getters ----

    fn admin(env: &Env) -> Address {
        env.storage().instance().get(&DataKey::Admin).unwrap()
    }

    fn token(env: &Env) -> Address {
        env.storage().instance().get(&DataKey::Token).unwrap()
    }

    fn round_closed(env: &Env) -> bool {
        env.storage()
            .instance()
            .get(&DataKey::RoundClosed)
            .unwrap_or(false)
    }

    fn paid_this_round(env: &Env) -> Map<Address, bool> {
        env.storage()
            .instance()
            .get(&DataKey::PaidThisRound)
            .unwrap_or_else(|| Map::new(env))
    }

    fn received(env: &Env) -> Map<Address, bool> {
        env.storage()
            .instance()
            .get(&DataKey::Received)
            .unwrap_or_else(|| Map::new(env))
    }

    fn received_count(env: &Env) -> u32 {
        env.storage()
            .instance()
            .get(&DataKey::ReceivedCount)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod test;
