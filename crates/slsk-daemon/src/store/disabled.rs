//! Stands in for the Postgres store in a `seekd` built without the
//! `postgres` feature. It can't be opened, so none of its methods run.
// The methods are async because the Postgres store's are.
#![allow(clippy::unused_async, clippy::unused_async_trait_impl)]

use std::convert::Infallible;
use std::time::SystemTime;

use slsk_core::remote::ChatTarget;

use super::{History, Restored, StoreError, Write};

#[derive(Clone)]
pub struct Store(Infallible);

impl Store {
    pub async fn open(_url: &str, _secret: &str) -> Result<Self, StoreError> {
        Err(StoreError::Unsupported)
    }

    pub fn write(&self, _write: Write) {
        match self.0 {}
    }

    pub async fn close(&self) {
        match self.0 {}
    }

    pub async fn restore(&self) -> Result<Restored, StoreError> {
        match self.0 {}
    }

    pub async fn history(
        &self,
        _target: &ChatTarget,
        _before: Option<SystemTime>,
        _skip: u32,
        _limit: u32,
    ) -> Result<History, StoreError> {
        match self.0 {}
    }
}
