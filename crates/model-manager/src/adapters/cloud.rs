//! NOT IMPLEMENTED. No code in this crate contacts a remote service.
use super::{Backend, Instance};
use crate::{registry::ModelSpec, Error, Result};
use async_trait::async_trait;

pub struct Cloud;

#[async_trait]
impl Backend for Cloud {
    async fn load(&self, _: &ModelSpec) -> Result<Box<dyn Instance>> {
        Err(Error::Unsupported("cloud providers".into()))
    }
}
