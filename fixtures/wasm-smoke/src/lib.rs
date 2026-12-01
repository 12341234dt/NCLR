//! A deliberately empty client mod for release checks.
//!
//! It subscribes to nothing and has no behaviour: the production loader must
//! still link it against the shipped standard library, accept its API layout
//! and run its initialization path.
use mod_api::Hooks;

#[derive(Default)]
pub struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {}
