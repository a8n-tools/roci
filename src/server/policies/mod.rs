//! Policy-based agent approval system.
//!
//! This module implements the configurable approval policies for agent registration.
//! Policies are evaluated in priority order, and the first matching policy determines
//! the action (approve, reject, or pending).

pub mod evaluator;
pub mod matcher;

pub use evaluator::PolicyEvaluator;
pub use matcher::{matches_cidr, matches_pattern, validate_totp};
