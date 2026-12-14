// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

//! In-memory proposal lifecycle. This does not authenticate a reviewer or write notes.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalError {
    NotApproved,
    AlreadyConsumed,
    StaleRevision,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Pending,
    Approved,
    Consumed,
    Stale,
}

pub struct Proposal {
    note_id: String,
    base_revision: u64,
    replacement: String,
    state: State,
}

impl Proposal {
    pub fn new(
        note_id: impl Into<String>,
        base_revision: u64,
        replacement: impl Into<String>,
    ) -> Self {
        Self {
            note_id: note_id.into(),
            base_revision,
            replacement: replacement.into(),
            state: State::Pending,
        }
    }

    pub fn note_id(&self) -> &str {
        &self.note_id
    }
    pub fn replacement(&self) -> &str {
        &self.replacement
    }
    pub fn base_revision(&self) -> u64 {
        self.base_revision
    }

    /// Call only after a trusted human review of this exact proposal.
    pub fn approve(&mut self, current_revision: u64) -> Result<(), ProposalError> {
        self.check_revision(current_revision)?;
        match self.state {
            State::Pending | State::Approved => {
                self.state = State::Approved;
                Ok(())
            }
            State::Consumed => Err(ProposalError::AlreadyConsumed),
            State::Stale => Err(ProposalError::StaleRevision),
        }
    }

    /// Consume after rechecking authorization and revision in the same transaction as the write.
    pub fn consume(&mut self, current_revision: u64) -> Result<&str, ProposalError> {
        self.check_revision(current_revision)?;
        match self.state {
            State::Pending => Err(ProposalError::NotApproved),
            State::Approved => {
                self.state = State::Consumed;
                Ok(&self.replacement)
            }
            State::Consumed => Err(ProposalError::AlreadyConsumed),
            State::Stale => Err(ProposalError::StaleRevision),
        }
    }

    fn check_revision(&mut self, revision: u64) -> Result<(), ProposalError> {
        match self.state {
            State::Consumed => Err(ProposalError::AlreadyConsumed),
            State::Stale => Err(ProposalError::StaleRevision),
            _ if revision != self.base_revision => {
                self.state = State::Stale;
                Err(ProposalError::StaleRevision)
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cannot_approve_a_proposal_for_a_changed_note() {
        let mut proposal = Proposal::new("note", 1, "new");
        assert_eq!(proposal.approve(2), Err(ProposalError::StaleRevision));
        assert_eq!(proposal.approve(1), Err(ProposalError::StaleRevision));
    }

    #[test]
    fn reviewed_content_cannot_be_replaced_after_approval() {
        let mut proposal = Proposal::new("note", 1, "reviewed");
        assert_eq!(proposal.note_id(), "note");
        assert_eq!(proposal.base_revision(), 1);
        assert_eq!(proposal.replacement(), "reviewed");
        assert_eq!(proposal.approve(1), Ok(()));
        assert_eq!(proposal.consume(1), Ok("reviewed"));
    }
}
