use std::fs;
use std::io;
use std::path::Path;

use proc_macro2::{TokenStream, TokenTree};
use syn::ext::IdentExt;
use syn::visit::{self, Visit};

pub(super) fn scan_sources(src: &Path, lib: &Path, errors: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            errors.push(format!(
                "cqc-domain has a source symlink at {}",
                path.display()
            ));
        } else if kind.is_dir() {
            scan_sources(&path, lib, errors)?;
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let source = fs::read_to_string(&path)?;
            errors.extend(
                source_violations(&source, path == lib)
                    .into_iter()
                    .map(|rule| format!("{}: {rule}", path.display())),
            );
        }
    }
    Ok(())
}

fn source_violations(source: &str, crate_root: bool) -> Vec<&'static str> {
    let Ok(tokens) = source.parse::<TokenStream>() else {
        return vec!["could not tokenize domain source"];
    };
    let Ok(file) = syn::parse2::<syn::File>(tokens.clone()) else {
        return vec!["could not parse domain source"];
    };
    let mut violations = Vec::new();
    if crate_root {
        check_root_attributes(&file, &mut violations);
    }
    let mut inspector = SourceInspector::default();
    inspector.visit_file(&file);
    if inspector.path_attr {
        violations.push("domain modules must use Cargo's ordinary source layout");
    }
    if contains_identifier(tokens, &["std", "include", "include_str", "include_bytes"]) {
        violations.push("domain source may not use std or include external source or data");
    }
    violations
}

fn check_root_attributes(file: &syn::File, violations: &mut Vec<&'static str>) {
    if !file.attrs.iter().any(|attr| attr.path().is_ident("no_std")) {
        violations.push("crate root must declare #![no_std]");
    }
    let forbids_unsafe = file.attrs.iter().any(|attr| {
        attr.path().is_ident("forbid")
            && attr
                .parse_args::<syn::Ident>()
                .is_ok_and(|lint| lint == "unsafe_code")
    });
    if !forbids_unsafe {
        violations.push("crate root must declare #![forbid(unsafe_code)]");
    }
}

#[derive(Default)]
struct SourceInspector {
    path_attr: bool,
}

impl<'ast> Visit<'ast> for SourceInspector {
    fn visit_attribute(&mut self, attribute: &'ast syn::Attribute) {
        self.path_attr |= attribute.path().is_ident("path");
        if attribute.path().is_ident("cfg_attr")
            && let syn::Meta::List(list) = &attribute.meta
        {
            self.path_attr |= contains_identifier(list.tokens.clone(), &["path"]);
        }
        visit::visit_attribute(self, attribute);
    }
}

fn contains_identifier(tokens: TokenStream, forbidden: &[&str]) -> bool {
    tokens.into_iter().any(|token| match token {
        TokenTree::Group(group) => contains_identifier(group.stream(), forbidden),
        TokenTree::Ident(ident) => forbidden.iter().any(|name| ident.unraw() == *name),
        _ => false,
    })
}

#[test]
fn rejects_std_and_external_source_even_behind_cfg_or_macros() {
    for source in [
        "extern crate std as runtime;",
        "use ::std::fs;",
        "use r#std::fs;",
        "include!(\"outside.rs\");",
        "macro_rules! hidden { () => { std::fs::read(path) }; }",
        "#[cfg_attr(unix, path = \"outside.rs\")] mod outside;",
    ] {
        assert!(!source_violations(source, false).is_empty(), "{source}");
    }
    assert!(
        source_violations(
            "#![no_std]\n#![forbid(unsafe_code)]\nextern crate alloc;\nuse alloc::vec::Vec;",
            true,
        )
        .is_empty()
    );
}
