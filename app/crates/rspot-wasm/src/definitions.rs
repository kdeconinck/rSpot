// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Resolves virtual definition imports in dependency order while preserving original file-local spans.
use std::collections::{BTreeMap, BTreeSet};

use rspot_core::{DefinitionAst, LiteralAst, Span, parse_definition_file};

use crate::{DefinitionProject, json, report};

/// A parsed definition with an optional path for legacy single-string requests.
pub(crate) struct DefinitionFile {
    /// Canonical workspace path, absent only for the legacy string API.
    pub path: Option<String>,
    /// Declarations retaining their original file-local spans.
    pub ast: DefinitionAst,
}

/// Formats a definition failure without changing the legacy single-string error schema.
pub(crate) fn error(path: Option<&str>, message: &str, span: Option<Span>) -> Vec<String> {
    let Some(path) = path else {
        return vec![report::error("definition", message, span)];
    };

    vec![json::object([
        ("kind", json::string("definition")),
        ("path", json::string(path)),
        ("message", json::string(message)),
        ("span", span.map_or_else(|| "null".into(), json::span)),
    ])]
}

/// Parses the entry and each imported file once, visiting dependencies before their importers.
pub(crate) fn load(project: &DefinitionProject<'_>) -> Result<Vec<DefinitionFile>, Vec<String>> {
    let mut inputs = BTreeMap::new();

    for &(path, text) in project.files {
        let canonical = normalize(path).ok_or_else(|| error(Some(path), "Invalid definition path", None))?;

        if inputs.insert(canonical, text).is_some() {
            return Err(error(Some(path), "Duplicate definition path", None));
        }
    }

    let mut resolver = Resolver {
        inputs,
        active: Vec::new(),
        loaded: BTreeSet::new(),
        files: Vec::new(),
    };

    resolver.visit(project.entry, None)?;

    Ok(resolver.files)
}

#[derive(Clone, Copy)]
struct ImportSite<'a> {
    path: &'a str,
    span: Span,
}

struct Resolver<'a> {
    inputs: BTreeMap<String, &'a str>,
    active: Vec<String>,
    loaded: BTreeSet<String>,
    files: Vec<DefinitionFile>,
}

impl Resolver<'_> {
    fn visit(&mut self, path: &str, site: Option<ImportSite<'_>>) -> Result<(), Vec<String>> {
        let canonical = self.resolve_visit_path(path, site)?;
        let Some(text) = self.load_pending_text(&canonical, path, site)? else {
            return Ok(());
        };

        let ast = parse_definition_file(text).map_err(|err| error(Some(&canonical), &err.message, Some(err.span)))?;

        self.active.push(canonical.clone());
        self.visit_imports(&canonical, &ast.imports)?;
        self.active.pop();
        self.loaded.insert(canonical.clone());
        self.files.push(DefinitionFile {
            path: Some(canonical),
            ast,
        });

        Ok(())
    }

    fn resolve_visit_path(&self, path: &str, site: Option<ImportSite<'_>>) -> Result<String, Vec<String>> {
        let canonical = normalize(path).ok_or_else(|| import_error(path, site, "Invalid definition path"))?;

        if self.active.contains(&canonical) {
            let chain = self.active.iter().map(String::as_str).chain([canonical.as_str()]);
            let message = format!("Import cycle: {}", chain.collect::<Vec<_>>().join(" -> "));

            return Err(import_error(path, site, &message));
        }

        Ok(canonical)
    }

    fn load_pending_text(
        &self,
        canonical: &str,
        path: &str,
        site: Option<ImportSite<'_>>,
    ) -> Result<Option<&str>, Vec<String>> {
        if self.loaded.contains(canonical) {
            return Ok(None);
        }

        if self.active.len() >= 128 {
            return Err(import_error(path, site, "Definition import nesting exceeds 128 files"));
        }

        self.inputs
            .get(canonical)
            .copied()
            .map(Some)
            .ok_or_else(|| import_error(path, site, &format!("Cannot read definition '{canonical}'")))
    }

    fn visit_imports(&mut self, canonical: &str, imports: &[LiteralAst]) -> Result<(), Vec<String>> {
        let parent = canonical.rsplit_once('/').map_or("", |(parent, _)| parent);

        for import in imports {
            let target = resolve_import_target(canonical, parent, import)?;
            let site = ImportSite {
                path: canonical,
                span: import.span,
            };

            self.visit(&target, Some(site))?;
        }

        Ok(())
    }
}

fn resolve_import_target(canonical: &str, parent: &str, import: &LiteralAst) -> Result<String, Vec<String>> {
    if import.value.starts_with('/') || import.value.starts_with('\\') {
        return Err(error(
            Some(canonical),
            "Imports require relative paths",
            Some(import.span),
        ));
    }

    if parent.is_empty() {
        return Ok(import.value.clone());
    }

    Ok(format!("{parent}/{}", import.value))
}

fn import_error(path: &str, site: Option<ImportSite<'_>>, message: &str) -> Vec<String> {
    site.map_or_else(
        || error(Some(path), message, None),
        |site| error(Some(site.path), message, Some(site.span)),
    )
}

fn normalize(path: &str) -> Option<String> {
    let path = path.replace('\\', "/");

    if path.starts_with('/') || path.contains(':') || path.chars().any(char::is_control) {
        return None;
    }

    let mut parts = Vec::new();

    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }

        if part == ".." {
            parts.pop()?;

            continue;
        }

        parts.push(part);
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}
