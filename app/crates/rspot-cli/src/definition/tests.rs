// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Definition loading through the public loader API.
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::load_definition;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("rspot_imports_{}_{id}", std::process::id()));

        fs::create_dir_all(&root).unwrap();

        Self(root)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);

        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();

        path
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn load_definition_relative_imports_loads_dependencies_before_local_sources() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write(
        "rules.rspot",
        "import \"parts/first.rspot\" source Root from \"*.txt\" {}",
    );

    ws.write(
        "parts/first.rspot",
        "import \"../shared.rspot\" source First from \"*.txt\" {}",
    );

    ws.write("shared.rspot", "source Shared from \"*.txt\" {}");

    // Act.
    let loaded = load_definition(&root).unwrap();
    let names = loaded
        .suite
        .plans
        .iter()
        .map(|plan| loaded.suite.interner.resolve(plan.name))
        .collect::<Vec<_>>();

    // Assert.
    assert_eq!(names, ["Shared", "First", "Root"]);
}

#[test]
fn load_definition_shared_import_loads_canonical_file_once() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write(
        "rules.rspot",
        "import \"a.rspot\" import \"b.rspot\" import \"./shared.rspot\"",
    );

    ws.write("a.rspot", "import \"shared.rspot\"");
    ws.write("b.rspot", "import \"./shared.rspot\"");
    ws.write("shared.rspot", "source Shared from \"*.txt\" {}");

    // Act.
    let loaded = load_definition(&root).unwrap();

    // Assert.
    assert_eq!(loaded.suite.plans.len(), 1);
}

#[test]
fn load_definition_cycle_reports_closing_import_location() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write("rules.rspot", "import \"other.rspot\"");
    let other = ws.write("other.rspot", "\nimport \"./rules.rspot\"");

    // Act.
    let error = load_definition(&root).err().unwrap();

    // Assert.
    assert!(error.starts_with(&format!("{}@2:8 - import cycle:", other.display())));
}

#[test]
fn load_definition_self_import_reports_cycle() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write("rules.rspot", "import \"rules.rspot\"");

    // Act.
    let error = load_definition(&root).err().unwrap();

    // Assert.
    assert!(error.starts_with(&format!("{}@1:8 - import cycle:", root.display())));
}

#[test]
fn load_definition_missing_import_reports_import_location() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write("rules.rspot", "\nimport \"missing.rspot\"");

    // Act.
    let error = load_definition(&root).err().unwrap();

    // Assert.
    assert!(error.starts_with(&format!("{}@2:8 - Cannot read '", root.display())));
}

#[test]
fn load_definition_imported_parse_error_reports_original_location() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write("rules.rspot", "import \"other.rspot\"");
    let other = ws.write(
        "other.rspot",
        "source txt from \"*.txt\" {\n  urgent R forbid \"x\" message \"m\"\n}",
    );

    // Act.
    let error = load_definition(&root).err().unwrap();

    // Assert.
    assert!(error.starts_with(&format!("{}@2:3 - ", other.display())));
}

#[test]
fn load_definition_imported_lower_error_reports_original_location() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write("rules.rspot", "import \"other.rspot\"");
    let other = ws.write(
        "other.rspot",
        "source txt from \"*.txt\" {\n  warn R forbid \"\" message \"m\"\n}",
    );

    // Act.
    let error = load_definition(&root).err().unwrap();

    // Assert.
    assert!(error.starts_with(&format!("{}@2:17 - ", other.display())));
}

#[test]
fn load_definition_duplicate_source_reports_second_declaration() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write("rules.rspot", "import \"other.rspot\"\nsource txt from \"*.txt\" {}");

    ws.write("other.rspot", "source txt from \"*.txt\" {}");

    // Act.
    let error = load_definition(&root).err().unwrap();

    // Assert.
    assert_eq!(error, format!("{}@2:8 - duplicate source 'txt'.", root.display()));
}

#[test]
fn load_definition_imported_join_error_reports_original_location() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write("rules.rspot", "import \"other.rspot\"");
    let other = ws.write(
        "other.rspot",
        concat!(
            "source Txt from \"*.txt\" { fact Item match name:ident }\n",
            "warn R require Txt.Item matching Missing.Item on (name) message \"m\""
        ),
    );

    // Act.
    let error = load_definition(&root).err().unwrap();

    // Assert.
    assert!(error.starts_with(&format!("{}@2:34 - ", other.display())));
}

#[test]
fn load_definition_imported_content_change_invalidates_cache_identity() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write("rules.rspot", "import \"shared.rspot\"");

    ws.write("shared.rspot", "source txt from \"*.txt\" {}");
    let before = load_definition(&root).unwrap();

    // Act.
    ws.write("shared.rspot", "source txt from \"*.txt\" {} // changed");
    let after = load_definition(&root).unwrap();

    // Assert.
    assert_ne!(before.text, after.text);
}

#[cfg(unix)]
#[test]
fn load_definition_symlink_import_loads_canonical_file_once() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write("rules.rspot", "import \"shared.rspot\" import \"alias.rspot\"");
    let shared = ws.write("shared.rspot", "source Shared from \"*.txt\" {}");

    std::os::unix::fs::symlink(shared, ws.0.join("alias.rspot")).unwrap();

    // Act.
    let loaded = load_definition(&root).unwrap();

    // Assert.
    assert_eq!(loaded.suite.plans.len(), 1);
}

#[cfg(unix)]
#[test]
fn load_definition_symlink_cycle_reports_import_location() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write("rules.rspot", "import \"alias.rspot\"");

    std::os::unix::fs::symlink(&root, ws.0.join("alias.rspot")).unwrap();

    // Act.
    let error = load_definition(&root).err().unwrap();

    // Assert.
    assert!(error.starts_with(&format!("{}@1:8 - import cycle:", root.display())));
}

#[test]
fn load_definition_defines_work_across_imports_in_any_order() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write(
        "rules.rspot",
        concat!(
            "import \"helpers.rspot\"\n",
            "define outer(text) = clean(text).replace(\".\", \"_\")\n",
            "source txt from \"*.txt\" {\n",
            "  fact Component per file {\n",
            "    component = outer(file.name)\n",
            "  }\n",
            "}\n",
        ),
    );

    ws.write(
        "helpers.rspot",
        "define clean(text) = trim_lower(text)\ndefine trim_lower(text) = text.trim().lower()\n",
    );

    // Act.
    let loaded = load_definition(&root).unwrap();

    // Assert.
    assert_eq!(loaded.suite.defines.len(), 3);
    assert_eq!(loaded.suite.expansions.len(), 1);
    assert_eq!(
        loaded.suite.expansions[0].expanded,
        r#"file.name.trim().lower().replace(".", "_")"#
    );
}

#[test]
fn load_definition_cross_file_define_recursion_reports_originating_file() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write(
        "rules.rspot",
        "import \"helpers.rspot\"\ndefine a(x) = b(x)\nsource txt from \"*.txt\" {}\n",
    );

    ws.write("helpers.rspot", "define b(x) = a(x)\n");

    // Act.
    let error = load_definition(&root).err().unwrap();

    // Assert.
    assert_eq!(
        error,
        format!("{}@2:15 - recursive definition cycle: b -> a -> b.", root.display())
    );
}

#[test]
fn load_definition_file_sets_work_across_imports_in_any_order() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write(
        "rules.rspot",
        concat!(
            "import \"sources.rspot\"\n",
            "files ProductionCode = \"**/*.cs\" excluding \"**/*Tests/**\", \"**/obj/**\"\n",
        ),
    );

    ws.write(
        "sources.rspot",
        "source Api from ProductionCode excluding \"**/Generated/**\" {}\n",
    );

    // Act.
    let loaded = load_definition(&root).unwrap();

    // Assert.
    assert_eq!(loaded.suite.file_sets.len(), 1);
    assert_eq!(loaded.suite.plans[0].file_set.as_deref(), Some("ProductionCode"));
    assert_eq!(loaded.suite.plans[0].includes, vec!["**/*.cs"]);
    assert_eq!(
        loaded.suite.plans[0].excludes,
        vec!["**/*Tests/**", "**/obj/**", "**/Generated/**"]
    );
}

#[test]
fn load_definition_shared_patterns_work_across_imports_in_any_order() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write(
        "rules.rspot",
        concat!(
            "import \"sources.rspot\"\n",
            "pattern qual = ident (\".\" ident)*\n",
            "pattern call = qual parens\n",
        ),
    );

    ws.write(
        "sources.rspot",
        "source Api from \"*.cs\" {\n  warn R forbid call message \"m\"\n}\n",
    );

    // Act.
    let loaded = load_definition(&root).unwrap();

    // Assert.
    assert_eq!(loaded.suite.patterns.len(), 2);
    assert_eq!(loaded.suite.plans[0].patterns.len(), 2);
}

#[test]
fn load_definition_duplicate_shared_pattern_reports_second_file() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write(
        "rules.rspot",
        concat!("import \"second.rspot\"\n", "pattern qual = ident\n"),
    );

    ws.write("second.rspot", "pattern qual = str\n");

    // Act.
    let error = load_definition(&root).err().unwrap();

    // Assert.
    assert_eq!(
        error,
        format!("{}@2:9 - duplicate pattern 'qual'.", root.display())
    );
}

#[test]
fn load_definition_duplicate_file_set_reports_second_declaration() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write(
        "rules.rspot",
        "import \"sets.rspot\"\nfiles ProductionCode = \"**/*.fs\"\nsource Code from ProductionCode {}\n",
    );

    ws.write("sets.rspot", "files ProductionCode = \"**/*.cs\"\n");

    // Act.
    let error = load_definition(&root).err().unwrap();

    // Assert.
    assert_eq!(
        error,
        format!("{}@2:7 - duplicate file set 'ProductionCode'.", root.display())
    );
}

#[test]
fn load_definition_unknown_file_set_reports_exact_location() {
    // Arrange.
    let ws = Workspace::new();
    let root = ws.write("rules.rspot", "import \"sources.rspot\"\n");
    let sources = ws.write("sources.rspot", "\nsource Api from Missing {}\n");

    // Act.
    let error = load_definition(&root).err().unwrap();

    // Assert.
    assert_eq!(
        error,
        format!("{}@2:17 - unknown file set 'Missing'.", sources.display())
    );
}
