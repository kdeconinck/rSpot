// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Zero-dependency ANSI terminal colors, text styles, and color-mode detection.
mod color;
mod mode;
mod style;

pub use color::Color;
pub use mode::AnsiMode;
pub use style::Style;
