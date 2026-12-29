// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Portable relative path mapping, entry shim generation, and import rewriting for bundles.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use super::index::OriginIndex;
use crate::definition::DefinitionOriginFile;

pub(super) fn build_definition_entries(
    files: &[DefinitionOriginFile],
    owner_file: usize,
    needed: &BTreeSet<usize>,
    index: &OriginIndex,
) -> Vec<(String, String)> {
    let (raw_paths, reserved_collision) = compute_definition_paths(owner_file, needed, index);
    let reachable_from_owner = reachable_imports(files, owner_file, needed, index);
    let owner_is_root_rules = raw_paths[&owner_file] == "rules.rspot";
    let need_shim = !owner_is_root_rules || reserved_collision || reachable_from_owner.len() < needed.len();

    let mut used = BTreeSet::new();

    if need_shim {
        used.insert("rules.rspot".to_string());
    }

    let zip_paths: BTreeMap<usize, String> = raw_paths
        .iter()
        .map(|(&idx, candidate)| (idx, uniquify_rspot_path(candidate, &mut used)))
        .collect();

    let mut result = Vec::with_capacity(needed.len() + usize::from(need_shim));

    if need_shim {
        let roots = entry_roots(files, owner_file, needed, &reachable_from_owner, index);
        let shim = roots
            .into_iter()
            .map(|idx| format!("import \"{}\"\n", zip_paths[&idx]))
            .collect::<String>();

        result.push(("rules.rspot".to_string(), shim));
    }

    let ordered: Vec<usize> = if need_shim {
        needed.iter().copied().collect()
    } else {
        std::iter::once(owner_file)
            .chain(needed.iter().copied().filter(|&idx| idx != owner_file))
            .collect()
    };

    for idx in ordered {
        let text = rewrite_imports(&files[idx], idx, needed, &zip_paths, index);

        result.push((zip_paths[&idx].clone(), text));
    }

    result
}

// Preserve real relative folder paths from the common ancestor of all needed definition files.
fn compute_definition_paths(
    owner_file: usize,
    needed: &BTreeSet<usize>,
    index: &OriginIndex,
) -> (BTreeMap<usize, String>, bool) {
    let needed_paths: Vec<&Path> = needed.iter().map(|&idx| index.canonical_paths[idx].as_path()).collect();
    let common_dir = common_ancestor_dir(&needed_paths);
    let mut raw_paths = BTreeMap::new();
    let mut reserved_collision = false;

    for &idx in needed {
        let path = &index.canonical_paths[idx];
        let rel = common_dir
            .as_deref()
            .and_then(|base| path.strip_prefix(base).ok())
            .and_then(|p| portable_path(&p.to_string_lossy()))
            .unwrap_or_else(|| fallback_def_path(path));

        let mut clean = if rel.ends_with(".rspot") {
            rel
        } else {
            format!("{rel}.rspot")
        };

        if clean.starts_with("files/") {
            clean = format!("defs/{clean}");
        }

        if idx != owner_file && clean == "rules.rspot" {
            reserved_collision = true;
        }

        raw_paths.insert(idx, clean);
    }

    (raw_paths, reserved_collision)
}

fn entry_roots(
    files: &[DefinitionOriginFile],
    owner_file: usize,
    needed: &BTreeSet<usize>,
    reachable_from_owner: &BTreeSet<usize>,
    index: &OriginIndex,
) -> Vec<usize> {
    let mut covered = reachable_from_owner.clone();
    let mut roots = vec![owner_file];

    for &idx in needed {
        if covered.contains(&idx) {
            continue;
        }

        let extra = reachable_imports(files, idx, needed, index);

        covered.extend(extra);
        roots.push(idx);
    }

    roots
}

fn reachable_imports(
    files: &[DefinitionOriginFile],
    start: usize,
    needed: &BTreeSet<usize>,
    index: &OriginIndex,
) -> BTreeSet<usize> {
    let mut visited = BTreeSet::new();
    let mut stack = vec![start];

    while let Some(idx) = stack.pop() {
        if !visited.insert(idx) {
            continue;
        }

        let next = files[idx]
            .ast
            .imports
            .iter()
            .filter_map(|import| index.resolve_import(&files[idx], &import.value))
            .filter(|target| needed.contains(target));

        stack.extend(next);
    }

    visited
}

fn common_ancestor_dir(paths: &[&Path]) -> Option<PathBuf> {
    let mut iter = paths.iter();
    let first = iter.next()?.parent()?.components().collect::<Vec<_>>();
    let mut prefix_len = first.len();

    for path in iter {
        let parent = path.parent()?;
        let shared = parent
            .components()
            .zip(first.iter())
            .take_while(|(a, b)| a == *b)
            .count();

        prefix_len = prefix_len.min(shared);
    }

    if prefix_len == 0 {
        return None;
    }

    let mut common = PathBuf::new();

    for component in &first[..prefix_len] {
        common.push(component.as_os_str());
    }

    Some(common)
}

fn fallback_def_path(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "imported.rspot".to_string());

    portable_path(&name).unwrap_or_else(|| "imported.rspot".to_string())
}

fn uniquify_rspot_path(candidate: &str, used: &mut BTreeSet<String>) -> String {
    if used.insert(candidate.to_string()) {
        return candidate.to_string();
    }

    let stem = candidate.strip_suffix(".rspot").unwrap_or(candidate);
    let mut n = 2usize;

    loop {
        let next = format!("{stem}_{n}.rspot");

        if used.insert(next.clone()) {
            return next;
        }

        n += 1;
    }
}

fn rewrite_imports(
    file: &DefinitionOriginFile,
    file_idx: usize,
    needed: &BTreeSet<usize>,
    zip_paths: &BTreeMap<usize, String>,
    index: &OriginIndex,
) -> String {
    let mut text = file.text.clone();
    let env = ImportRewriteEnv {
        file,
        from_path: &zip_paths[&file_idx],
        needed,
        zip_paths,
        index,
    };

    let mut imports: Vec<_> = file.ast.imports.iter().collect();

    imports.sort_by_key(|item| std::cmp::Reverse(item.span.start));

    for import in imports {
        rewrite_single_import(&mut text, import, &env);
    }

    text
}

struct ImportRewriteEnv<'a> {
    file: &'a DefinitionOriginFile,
    from_path: &'a str,
    needed: &'a BTreeSet<usize>,
    zip_paths: &'a BTreeMap<usize, String>,
    index: &'a OriginIndex,
}

fn rewrite_single_import(text: &mut String, import: &rspot_core::LiteralAst, env: &ImportRewriteEnv<'_>) {
    let target = env
        .index
        .resolve_import(env.file, &import.value)
        .filter(|idx| env.needed.contains(idx));

    let Some(target_idx) = target else {
        remove_line_containing(text, import.span.start as usize);

        return;
    };

    let rel = relative_zip_path(env.from_path, &env.zip_paths[&target_idx]);
    let start = import.span.start as usize;
    let end = import.span.end as usize;

    if end <= text.len() && start <= end {
        text.replace_range(start..end, &format!("\"{rel}\""));
    }
}

fn relative_zip_path(from_file: &str, to_file: &str) -> String {
    let from_parts: Vec<&str> = from_file.split('/').collect();
    let to_parts: Vec<&str> = to_file.split('/').collect();
    let from_dir = &from_parts[..from_parts.len().saturating_sub(1)];
    let to_dir = &to_parts[..to_parts.len().saturating_sub(1)];
    let common = from_dir.iter().zip(to_dir.iter()).take_while(|(a, b)| a == b).count();
    let mut parts = Vec::with_capacity((from_dir.len() - common) + (to_parts.len() - common));

    parts.extend(std::iter::repeat_n("..", from_dir.len() - common));
    parts.extend(to_parts[common..].iter().copied());

    parts.join("/")
}

fn remove_line_containing(text: &mut String, byte_pos: usize) {
    let pos = byte_pos.min(text.len());
    let start = text[..pos].rfind('\n').map_or(0, |idx| idx + 1);
    let end = text[pos..].find('\n').map_or(text.len(), |offset| pos + offset + 1);

    text.replace_range(start..end, "");
}

pub(super) fn portable_path(raw: &str) -> Option<String> {
    let normalized = raw.trim().replace('\\', "/");

    if normalized.is_empty()
        || normalized
            .chars()
            .any(|ch| matches!(ch, '\x00'..='\x1f' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return None;
    }

    let path = Path::new(&normalized);

    if path.is_absolute() {
        return None;
    }

    let mut parts = Vec::new();

    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?.to_string()),
            _ => return None,
        }
    }

    if parts.is_empty() {
        return None;
    }

    Some(parts.join("/"))
}
