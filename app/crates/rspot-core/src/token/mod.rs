// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Zero-copy token types and token streams with unknown-span tracking.
mod entry;
mod stream;
mod token_id;

pub use entry::Token;
pub use stream::TokenStream;
pub use token_id::TokenId;
