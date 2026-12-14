// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Pure authorization decisions. Callers must obtain these facts from trusted sources.

use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultState {
    Locked,
    Unlocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceState {
    Active,
    Revoked,
}

/// Agent operations; direct writes are intentionally absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Read,
    Propose,
}

#[derive(Debug, PartialEq, Eq)]
pub enum AccessError {
    VaultLocked,
    DeviceRevoked,
    OutOfScope,
    ProposalNotAllowed,
}

pub struct AccessContext {
    vault: VaultState,
    device: DeviceState,
    allowed_notes: HashSet<String>,
    proposals_allowed: bool,
}

impl AccessContext {
    /// A snapshot for one decision, not a source of authenticated identity or grants.
    pub fn new<I, S>(vault: VaultState, device: DeviceState, allowed_notes: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            vault,
            device,
            allowed_notes: allowed_notes.into_iter().map(Into::into).collect(),
            proposals_allowed: false,
        }
    }

    /// Grant proposal permission within the existing note scope; does not authenticate a caller.
    pub fn with_proposals(mut self) -> Self {
        self.proposals_allowed = true;
        self
    }

    pub fn authorize(&self, note_id: &str, operation: Operation) -> Result<(), AccessError> {
        if self.device == DeviceState::Revoked {
            return Err(AccessError::DeviceRevoked);
        }
        if self.vault == VaultState::Locked {
            return Err(AccessError::VaultLocked);
        }
        if !self.allowed_notes.contains(note_id) {
            return Err(AccessError::OutOfScope);
        }
        if operation == Operation::Propose && !self.proposals_allowed {
            return Err(AccessError::ProposalNotAllowed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_grant_denies_all_notes() {
        let context = AccessContext::new(
            VaultState::Unlocked,
            DeviceState::Active,
            Vec::<String>::new(),
        );
        assert_eq!(
            context.authorize("note", Operation::Read),
            Err(AccessError::OutOfScope)
        );
    }

    #[test]
    fn proposal_grant_is_explicit_and_never_extends_scope() {
        let read_only = AccessContext::new(VaultState::Unlocked, DeviceState::Active, ["one"]);
        assert_eq!(read_only.authorize("one", Operation::Read), Ok(()));
        assert_eq!(
            read_only.authorize("one", Operation::Propose),
            Err(AccessError::ProposalNotAllowed)
        );
        let granted = read_only.with_proposals();
        assert_eq!(granted.authorize("one", Operation::Propose), Ok(()));
        assert_eq!(
            granted.authorize("other", Operation::Propose),
            Err(AccessError::OutOfScope)
        );
    }

    #[test]
    fn locked_and_revoked_fail_before_scope_check() {
        let locked = AccessContext::new(
            VaultState::Locked,
            DeviceState::Active,
            Vec::<String>::new(),
        );
        assert_eq!(
            locked.authorize("note", Operation::Read),
            Err(AccessError::VaultLocked)
        );
        let revoked = AccessContext::new(
            VaultState::Unlocked,
            DeviceState::Revoked,
            Vec::<String>::new(),
        );
        assert_eq!(
            revoked.authorize("note", Operation::Propose),
            Err(AccessError::DeviceRevoked)
        );
    }
}
