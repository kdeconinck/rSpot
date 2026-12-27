// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Hierarchical tree and indented-block terminal renderers.
mod indent;
mod node;

pub use indent::render_indented;
pub use node::TreeNode;
