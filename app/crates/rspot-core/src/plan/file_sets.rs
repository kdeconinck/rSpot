// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Validation and resolution of top-level `files` named file sets.
use std::collections::BTreeMap;

use super::{ErrorOrigin, LocatedLowerError, LowerError};
use crate::{FileSetDeclAst, SourceAst};

/// Validated `files` declaration stored inside a [`FileSetEnv`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledFileSet {
    /// Declared name of the file set.
    pub name: String,

    /// Unescaped glob patterns selecting target files.
    pub includes: Vec<String>,

    /// Unescaped glob patterns excluding target files.
    pub excludes: Vec<String>,
}

/// Global table of validated `files` declarations used to resolve source globs before discovery.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileSetEnv {
    sets: Vec<CompiledFileSet>,
    index: BTreeMap<String, usize>,
}

impl FileSetEnv {
    /// Returns an empty file set environment.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Returns `true` when no `files` declarations are registered.
    pub fn is_empty(&self) -> bool {
        self.sets.is_empty()
    }

    /// Returns all validated file sets in declaration order.
    pub fn sets(&self) -> &[CompiledFileSet] {
        &self.sets
    }

    /// Looks up a validated file set by name.
    pub fn get(&self, name: &str) -> Option<&CompiledFileSet> {
        self.index.get(name).map(|&idx| &self.sets[idx])
    }

    /// Validates all `files` declarations globally (order-independent) and rejects duplicate names.
    pub fn compile(decls: &[FileSetDeclAst]) -> Result<Self, LocatedLowerError> {
        let mut sets = Vec::with_capacity(decls.len());
        let mut index = BTreeMap::new();

        for (idx, decl) in decls.iter().enumerate() {
            if index.contains_key(&decl.name) {
                return Err(LocatedLowerError::new(
                    ErrorOrigin::FileSet(idx),
                    LowerError::new(format!("duplicate file set '{}'", decl.name), decl.name_span),
                ));
            }

            index.insert(decl.name.clone(), idx);
            sets.push(CompiledFileSet {
                name: decl.name.clone(),
                includes: decl.includes.clone(),
                excludes: decl.excludes.clone(),
            });
        }

        Ok(Self { sets, index })
    }

    /// Replaces a source's named file set reference with its include and exclude globs.
    /// The source's own `excluding` patterns are appended after the set's exclusions.
    pub fn resolve_source(&self, source: &SourceAst) -> Result<SourceAst, LowerError> {
        let Some(set_ref) = &source.file_set else {
            return Ok(source.clone());
        };

        let Some(file_set) = self.get(&set_ref.value) else {
            return Err(LowerError::new(
                format!("unknown file set '{}'", set_ref.value),
                set_ref.span,
            ));
        };

        let mut resolved = source.clone();

        resolved.includes = file_set.includes.clone();
        let mut excludes = file_set.excludes.clone();

        excludes.extend(source.excludes.iter().cloned());
        resolved.excludes = excludes;

        Ok(resolved)
    }
}

/// Formats a compiled file set for display in `rspot plan`.
pub fn format_file_set(file_set: &CompiledFileSet) -> String {
    let includes = file_set.includes.join(", ");

    if file_set.excludes.is_empty() {
        format!("{} = {includes}", file_set.name)
    } else {
        format!(
            "{} = {includes} excluding {}",
            file_set.name,
            file_set.excludes.join(", ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{FileSetEnv, format_file_set};
    use crate::{ErrorOrigin, Span, parse_definition_file};

    #[test]
    fn compile_duplicate_file_set_reports_second_name_span() {
        // Arrange.
        let source = "files Code = \"**/*.cs\"\nfiles Code = \"**/*.fs\"";
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let err = FileSetEnv::compile(&parsed.file_sets).unwrap_err();

        // Assert.
        assert_eq!(err.origin, ErrorOrigin::FileSet(1));
        assert_eq!(err.error.message, "duplicate file set 'Code'");
        assert_eq!(err.error.span, Span::new(29, 33));
    }

    #[test]
    fn resolve_source_replaces_set_and_appends_source_excludes() {
        // Arrange.
        let source = r#"
files ProductionCode = "**/*.cs" excluding "**/*Tests/**", "**/obj/**"
source Api from ProductionCode excluding "**/Generated/**" {}
"#;
        let parsed = parse_definition_file(source).unwrap();
        let env = FileSetEnv::compile(&parsed.file_sets).unwrap();

        // Act.
        let resolved = env.resolve_source(parsed.source.as_ref().unwrap()).unwrap();

        // Assert.
        assert_eq!(
            resolved.file_set.as_ref().map(|lit| lit.value.as_str()),
            Some("ProductionCode")
        );
        assert_eq!(resolved.includes, vec!["**/*.cs"]);
        assert_eq!(resolved.excludes, vec!["**/*Tests/**", "**/obj/**", "**/Generated/**"]);
    }

    #[test]
    fn resolve_source_unknown_set_reports_exact_span() {
        // Arrange.
        let source = "source Api from Missing {}";
        let parsed = parse_definition_file(source).unwrap();
        let env = FileSetEnv::empty();

        // Act.
        let err = env.resolve_source(parsed.source.as_ref().unwrap()).unwrap_err();

        // Assert.
        assert_eq!(err.message, "unknown file set 'Missing'");
        assert_eq!(err.span, Span::new(16, 23));
    }

    #[test]
    fn format_file_set_includes_and_excludes_renders_declaration() {
        // Arrange.
        let source = r#"files Code = "**/*.cs", "**/*.fs" excluding "**/obj/**""#;
        let parsed = parse_definition_file(source).unwrap();
        let env = FileSetEnv::compile(&parsed.file_sets).unwrap();

        // Act.
        let rendered = format_file_set(&env.sets()[0]);

        // Assert.
        assert_eq!(rendered, "Code = **/*.cs, **/*.fs excluding **/obj/**");
    }

    #[test]
    fn format_file_set_without_excludes_omits_excluding_clause() {
        // Arrange.
        let source = r#"files Docs = "**/*.md""#;
        let parsed = parse_definition_file(source).unwrap();
        let env = FileSetEnv::compile(&parsed.file_sets).unwrap();

        // Act.
        let rendered = format_file_set(&env.sets()[0]);

        // Assert.
        assert_eq!(rendered, "Docs = **/*.md");
    }

    #[test]
    fn lower_source_unresolved_file_set_reports_exact_span() {
        // Arrange.
        let source = "source Api from Missing {}";
        let parsed = parse_definition_file(source).unwrap();
        let mut interner = crate::Interner::new();

        // Act.
        let err = crate::lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "unknown file set 'Missing'");
        assert_eq!(err.span, Span::new(16, 23));
    }
}
