//! In-memory receipts for revision-guarded edits. Only the session owner
//! dispatches requests, so nothing else can edit between lookup and insert.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use confu_json::Value;
use confu_session::Actor;

use crate::envelope::Params;
use crate::{Caller, Code, Error, MAX_ID};

pub(super) const MAX_KEYS: usize = 1024;
const MAX_BYTES: usize = 16 << 20;

type Outcome = Result<Value, Error>;

struct Receipt {
    generation: u64,
    actor: Actor,
    key: String,
    method: &'static str,
    body: String,
    outcome: Outcome,
    bytes: usize,
}

#[derive(Default)]
pub(super) struct Receipts {
    recent: VecDeque<Receipt>,
    generation: u64,
    bytes: usize,
}

impl Receipts {
    pub fn token(&self, session: &str) -> String {
        format!("{session}:{}", self.generation)
    }

    pub fn forget(&mut self, actor: Actor, key: &str) {
        let at = (self.recent.iter()).position(|r| r.actor == actor && r.key == key);
        if let Some(gone) = at.and_then(|at| self.recent.remove(at)) {
            self.bytes -= gone.bytes;
        }
    }

    fn remember(&mut self, receipt: Receipt) {
        self.bytes += receipt.bytes;
        self.recent.push_back(receipt);
        while self.recent.len() > MAX_KEYS || self.bytes > MAX_BYTES {
            let old = self.recent.pop_front().expect("over a receipt limit");
            self.bytes -= old.bytes;
            // A cache miss with this token might now be a retry, even
            // without a revision change. Retained hits remain valid.
            if old.generation == self.generation {
                self.generation += 1;
            }
        }
    }
}

impl super::Server {
    /// Called only after checking the caller's current grants.
    pub(super) fn keyed_edit(
        &mut self,
        caller: &Caller,
        method: &'static str,
        params: &[(String, Value)],
        now_ms: f64,
    ) -> Outcome {
        let actor = caller.actor;
        let is_meta = |key: &str| matches!(key, "requestKey" | "retryToken");
        let meta: Vec<_> = params.iter().filter(|(k, _)| is_meta(k)).cloned().collect();
        let meta = Params::new(&meta, &["requestKey", "retryToken"])?;
        let key = Params::need("requestKey", meta.string("requestKey")?)?;
        if key.is_empty() || key.len() > MAX_ID {
            return Err(
                Error::new(Code::OutOfRange, format!("from 1 to {MAX_ID} bytes")).at("requestKey"),
            );
        }
        let token = Params::need("retryToken", meta.string("retryToken")?)?;
        let stale = || {
            Error::new(
                Code::StaleSession,
                "retry expired or session reopened, inspect before deciding on a new edit",
            )
            .at("retryToken")
        };
        if !matches!(token.rsplit_once(':'), Some((session, _)) if session == self.session_id) {
            return Err(stale());
        }
        let request = Value::Object(params.to_vec());
        let body = request
            .canonical()
            .map_err(|why| Error::params("requestKey", why))?;
        if let Some(old) = self
            .receipts
            .recent
            .iter()
            .find(|r| r.actor == actor && r.key == key)
        {
            if old.method != method || old.body != body {
                return Err(Error::new(
                    Code::RequestKeyMismatch,
                    "key already used for a different edit",
                )
                .at("requestKey"));
            }
            return old.outcome.clone();
        }
        if token != self.receipts.token(&self.session_id) {
            return Err(stale());
        }
        let Value::Object(mut fields) = request else {
            unreachable!()
        };
        fields.retain(|(key, _)| !is_meta(key));
        if fields.iter().any(|(name, _)| name == "gesture") {
            return Err(Error::params(
                "gesture",
                "gesture leases cannot use request keys",
            ));
        }
        let outcome = self.edit(caller, method, &fields, now_ms);
        let bytes = body.len()
            + match &outcome {
                Ok(value) => value.to_string().len(),
                Err(error) => error.to_value().to_string().len(),
            };
        self.receipts.remember(Receipt {
            generation: self.receipts.generation,
            actor,
            key: key.to_string(),
            method,
            body,
            outcome: outcome.clone(),
            bytes,
        });
        outcome
    }
}
