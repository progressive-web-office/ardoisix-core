// SPDX-FileCopyrightText: 2026 Sébastien Celles
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Port for wrapping and recovering key material without exporting protector keys.
//!
//! The concrete provider must authenticate context and enforce any required user
//! presence. This interface alone cannot prove either property.

pub trait KeyProtector {
    type Key;
    type Context;
    type Protected;
    type Error;

    fn protect(
        &self,
        key: &Self::Key,
        context: &Self::Context,
    ) -> Result<Self::Protected, Self::Error>;
    fn unprotect(
        &self,
        protected: &Self::Protected,
        context: &Self::Context,
    ) -> Result<Self::Key, Self::Error>;
}
