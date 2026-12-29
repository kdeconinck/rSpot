// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Resolves definition imports in dependency order while preserving original error locations.
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use rspot_core::{DefinitionAst, Span, parse_definition_file};

use super::format_span_error;

/// One parsed file with its original text and filesystem location.
pub(super) struct DefinitionFile {
    /// Path used to load this file and resolve its relative imports.
    pub path: PathBuf,
    /// Unmodified file contents, used for diagnostics and cache identity.
    pub text: String,
    /// Parsed declarations whose spans refer to this file's text.
    pub ast: DefinitionAst,
}

/// Loads each canonical file once, visiting imports before local declarations.
pub(super) fn load_files(path: &Path) -> Result<Vec<DefinitionFile>, String> {
    let mut resolver = Resolver {
        files: Vec::new(),
        active: Vec::new(),
        loaded: BTreeSet::new(),
    };

    resolver.visit(path, None)?;

    Ok(resolver.files)
}

#[derive(Clone, Copy)]
struct ImportSite<'a> {
    file: &'a DefinitionFile,
    span: Span,
}

impl ImportSite<'_> {
    fn error(self, message: &str) -> String {
        format_span_error(&self.file.path, &self.file.text, message, self.span)
    }
}

struct Resolver {
    files: Vec<DefinitionFile>,
    active: Vec<PathBuf>,
    loaded: BTreeSet<PathBuf>,
}

impl Resolver {
    fn visit(&mut self, path: &Path, site: Option<ImportSite<'_>>) -> Result<(), String> {
        let canonical = fs::canonicalize(path).map_err(|error| access_error(path, error, site))?;

        if let Some(start) = self.active.iter().position(|active| active == &canonical) {
            let chain = self.active[start..].iter().chain(std::iter::once(&canonical));
            let chain = chain
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(" -> ");

            let message = format!("import cycle: {chain}");

            if let Some(site) = site {
                return Err(site.error(&message));
            }

            return Err(message);
        }

        if self.loaded.contains(&canonical) {
            return Ok(());
        }

        let file = read_file(path, site)?;

        self.active.push(canonical.clone());

        for import in &file.ast.imports {
            let imported = path.parent().unwrap_or_else(|| Path::new(".")).join(&import.value);
            let site = ImportSite {
                file: &file,
                span: import.span,
            };

            self.visit(&imported, Some(site))?;
        }

        self.active.pop();
        self.loaded.insert(canonical);
        self.files.push(file);

        Ok(())
    }
}

fn read_file(path: &Path, site: Option<ImportSite<'_>>) -> Result<DefinitionFile, String> {
    let text = fs::read_to_string(path).map_err(|error| access_error(path, error, site))?;
    let ast = parse_definition_file(&text).map_err(|err| format_span_error(path, &text, &err.message, err.span))?;

    Ok(DefinitionFile {
        path: path.into(),
        text,
        ast,
    })
}

fn access_error(path: &Path, error: std::io::Error, site: Option<ImportSite<'_>>) -> String {
    let message = format!("Cannot read '{}': {error}", path.display());

    site.map_or_else(|| format!("{message}."), |site| site.error(&message))
}
