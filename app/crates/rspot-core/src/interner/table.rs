// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Deduplicating string table mapping unique strings to [`Symbol`] handles.
use std::collections::HashMap;

use super::Symbol;

/// Stores each unique string once and maps it to a compact [`Symbol`].
#[derive(Debug, Default)]
pub struct Interner {
    strings: Vec<String>,
    lookup: HashMap<String, Symbol>,
}

impl Interner {
    /// Creates an empty interner.
    pub fn new() -> Self {
        Self::default()
    }

    /// Interns `value`, returning its existing [`Symbol`] if already present.
    pub fn intern(&mut self, value: &str) -> Symbol {
        if let Some(&symbol) = self.lookup.get(value) {
            return symbol;
        }

        let symbol = Symbol(u32::try_from(self.strings.len()).expect("interner exceeds u32::MAX"));
        let owned = value.to_string();

        self.strings.push(owned.clone());
        self.lookup.insert(owned, symbol);

        symbol
    }

    /// Returns the string associated with `symbol`.
    pub fn resolve(&self, symbol: Symbol) -> &str {
        &self.strings[symbol.0 as usize]
    }

    /// Returns the number of unique interned strings.
    pub fn len(&self) -> usize {
        self.strings.len()
    }

    /// Returns `true` if no strings have been interned.
    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::{Interner, Symbol};

    #[test]
    fn intern_first_string_returns_symbol_zero() {
        // Arrange.
        let mut interner = Interner::new();

        // Act.
        let symbol = interner.intern("NO_TODO");

        // Assert.
        assert_eq!(symbol, Symbol(0));
    }

    #[test]
    fn intern_duplicate_string_returns_same_symbol() {
        // Arrange.
        let mut interner = Interner::new();
        let first = interner.intern("NO_TODO");

        // Act.
        let second = interner.intern("NO_TODO");

        // Assert.
        assert_eq!(second, first);
    }

    #[test]
    fn intern_distinct_strings_returns_different_symbols() {
        // Arrange.
        let mut interner = Interner::new();
        let first = interner.intern("NO_TODO");

        // Act.
        let second = interner.intern("Endpoint");

        // Assert.
        assert_ne!(second, first);
    }

    #[test]
    fn resolve_interned_symbol_returns_original_string() {
        // Arrange.
        let mut interner = Interner::new();
        let symbol = interner.intern("NO_TODO");

        // Act.
        let text = interner.resolve(symbol);

        // Assert.
        assert_eq!(text, "NO_TODO");
    }

    #[test]
    fn len_with_duplicate_counts_only_unique_strings() {
        // Arrange.
        let mut interner = Interner::new();

        interner.intern("a");
        interner.intern("b");
        interner.intern("a");

        // Act.
        let count = interner.len();

        // Assert.
        assert_eq!(count, 2);
    }

    #[test]
    fn is_empty_new_interner_returns_true() {
        // Arrange.
        let interner = Interner::new();

        // Act.
        let empty = interner.is_empty();

        // Assert.
        assert!(empty);
    }

    #[test]
    fn is_empty_non_empty_interner_returns_false() {
        // Arrange.
        let mut interner = Interner::new();

        interner.intern("a");

        // Act.
        let empty = interner.is_empty();

        // Assert.
        assert!(!empty);
    }
}
