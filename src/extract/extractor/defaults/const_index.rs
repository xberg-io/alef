//! A crate-wide index of `const` items, so a default can name a constant another module declares.
//!
//! A name is followed through `use` declarations the way the compiler would. Anything with no
//! single readable value (an external path, a call, a cycle, `#[cfg]` variants that differ) has
//! none, which leaves the default unresolved. ~keep

use super::{ConstLookup, const_literal_value, fold_binary, list_value};
use crate::core::ir::DefaultValue;
use crate::extract::extractor::helpers::is_test_gated;
use crate::extract::extractor::paths::{derive_module_path, module_children_dir};
use ahash::{AHashMap, AHashSet};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// How many constant and `use` hops one lookup follows; it also ends a cycle.
const MAX_HOPS: usize = 32;

/// How many names one lookup reads, which bounds a tangle of `use` declarations importing each other.
const MAX_READS: usize = 10_000;

#[derive(Default)]
struct Module {
    /// Keyed `NAME`, or `Type::NAME` for an associated const. Several entries are `#[cfg]` variants.
    consts: AHashMap<String, Vec<syn::Expr>>,
    imports: AHashMap<String, Vec<Vec<String>>>,
    globs: Vec<Vec<String>>,
    children: AHashSet<String>,
}

#[derive(Default)]
struct ConstIndex {
    modules: AHashMap<String, Module>,
    visited: AHashSet<PathBuf>,
}

thread_local! {
    static INSTALLED: RefCell<Rc<ConstIndex>> = RefCell::default();
}

/// Restores the previously installed index when dropped.
pub(crate) struct ConstIndexGuard(Rc<ConstIndex>);

impl Drop for ConstIndexGuard {
    fn drop(&mut self) {
        INSTALLED.set(std::mem::take(&mut self.0));
    }
}

/// Index the constants of the crate rooted at `sources` for as long as the guard lives.
pub(crate) fn install(sources: &[&Path], crate_src_dir: Option<&Path>) -> ConstIndexGuard {
    let mut index = ConstIndex::default();
    for source in sources {
        let module = derive_module_path(source, crate_src_dir);
        index.file(source, module.is_empty(), &module);
    }
    ConstIndexGuard(INSTALLED.replace(Rc::new(index)))
}

/// The constants one module can name.
pub(crate) struct ModuleConsts {
    index: Rc<ConstIndex>,
    module: String,
}

/// The view from `module`, whose items are `items`.
pub(crate) fn module_consts(module: &str, items: &[syn::Item]) -> ModuleConsts {
    let installed = INSTALLED.with_borrow(Rc::clone);
    let index = if installed.modules.contains_key(module) {
        installed
    } else {
        let mut local = ConstIndex::default();
        local.items(items, Path::new(""), false, module);
        Rc::new(local)
    };
    ModuleConsts {
        index,
        module: module.to_string(),
    }
}

/// Every readable constant `items` declare, keyed `NAME` or `Type::NAME`.
#[cfg(test)]
pub(crate) fn collect_literal_consts(items: &[syn::Item]) -> AHashMap<String, DefaultValue> {
    let view = module_consts("", items);
    let declared = view
        .index
        .modules
        .get("")
        .into_iter()
        .flat_map(|module| module.consts.keys());
    declared
        .filter_map(|key| Some((key.clone(), Search::new(&view.index).member("", key, 0)?)))
        .collect()
}

impl ConstLookup for ModuleConsts {
    fn lookup(&self, path: &str) -> Option<DefaultValue> {
        let segments: Vec<String> = path.split("::").map(str::to_string).collect();
        Search::new(&self.index).resolve(&self.module, &segments, 0)
    }
}

fn child_path(module: &str, name: &str) -> String {
    if module.is_empty() {
        name.to_string()
    } else {
        format!("{module}::{name}")
    }
}

impl ConstIndex {
    fn file(&mut self, path: &Path, is_crate_root: bool, module: &str) {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !self.visited.insert(canonical) {
            return;
        }
        // Extraction has already failed loudly on any file it needs and cannot read. ~keep
        let Some(file) = std::fs::read_to_string(path)
            .ok()
            .and_then(|content| syn::parse_file(&content).ok())
        else {
            return;
        };
        self.items(&file.items, path, is_crate_root, module);
    }

    fn items(&mut self, items: &[syn::Item], path: &Path, is_crate_root: bool, module: &str) {
        self.modules.entry(module.to_string()).or_default();
        for item in items {
            match item {
                syn::Item::Const(item) if !is_test_gated(&item.attrs) => {
                    self.declare(module, item.ident.to_string(), &item.expr);
                }
                syn::Item::Impl(item) if item.trait_.is_none() && !is_test_gated(&item.attrs) => {
                    self.associated_consts(module, item);
                }
                syn::Item::Use(item) if item.leading_colon.is_none() && !is_test_gated(&item.attrs) => {
                    let entry = self.modules.entry(module.to_string()).or_default();
                    record_use(&item.tree, &mut Vec::new(), entry);
                }
                syn::Item::Mod(item) if !is_test_gated(&item.attrs) => {
                    self.module(item, path, is_crate_root, module);
                }
                _ => {}
            }
        }
    }

    fn declare(&mut self, module: &str, name: String, value: &syn::Expr) {
        let entry = self.modules.entry(module.to_string()).or_default();
        entry.consts.entry(name).or_default().push(value.clone());
    }

    fn associated_consts(&mut self, module: &str, item: &syn::ItemImpl) {
        let syn::Type::Path(self_ty) = &*item.self_ty else {
            return;
        };
        let Some(owner) = self_ty.path.segments.last() else {
            return;
        };
        for impl_item in &item.items {
            if let syn::ImplItem::Const(constant) = impl_item
                && !is_test_gated(&constant.attrs)
            {
                self.declare(module, format!("{}::{}", owner.ident, constant.ident), &constant.expr);
            }
        }
    }

    fn module(&mut self, item: &syn::ItemMod, path: &Path, is_crate_root: bool, parent: &str) {
        let name = item.ident.to_string();
        let module = child_path(parent, &name);
        self.modules
            .entry(parent.to_string())
            .or_default()
            .children
            .insert(name.clone());
        if let Some((_, items)) = &item.content {
            self.items(items, path, is_crate_root, &module);
            return;
        }
        let directory = module_children_dir(path, is_crate_root);
        let name = name.strip_prefix("r#").unwrap_or(&name);
        let candidates = [
            directory.join(format!("{name}.rs")),
            directory.join(name).join("mod.rs"),
        ];
        if let Some(child) = candidates.iter().find(|candidate| candidate.exists()) {
            self.file(child, false, &module);
        }
    }

    fn glob_targets(&self, module: &str) -> Vec<String> {
        let globs = self
            .modules
            .get(module)
            .map(|entry| entry.globs.as_slice())
            .unwrap_or_default();
        globs.iter().filter_map(|glob| self.module_of(module, glob)).collect()
    }

    /// Whether `module` itself gives `path` a meaning.
    fn binds(&self, module: &str, path: &[String]) -> bool {
        let (Some(entry), Some((head, rest))) = (self.modules.get(module), path.split_first()) else {
            return false;
        };
        entry.imports.contains_key(head)
            || (!rest.is_empty() && entry.children.contains(head))
            || entry.consts.contains_key(&path.join("::"))
    }

    /// The module `path` names when written in `module`, if the crate declares it.
    fn module_of(&self, module: &str, path: &[String]) -> Option<String> {
        let mut current = module.to_string();
        for (position, segment) in path.iter().enumerate() {
            current = match segment.as_str() {
                "crate" if position == 0 => String::new(),
                "self" if position == 0 => current,
                "super" => parent_of(&current)?.to_string(),
                name if self.modules.get(&current)?.children.contains(name) => child_path(&current, name),
                _ => return None,
            };
        }
        Some(current)
    }
}

/// Each `(module, path)` read so far, and its value.
type Seen = AHashMap<(String, Vec<String>), Option<DefaultValue>>;

/// One lookup, remembering each name it has read so that modules re-exporting each other are not
/// walked once per route through them.
struct Search<'a> {
    index: &'a ConstIndex,
    seen: RefCell<Seen>,
    /// The names being read, by how deep in the lookup each one is.
    reading: RefCell<AHashMap<(String, Vec<String>), usize>>,
    /// The shallowest name the current read ran into, `usize::MAX` for none.
    reached: Cell<usize>,
    reads: Cell<usize>,
}

impl<'a> Search<'a> {
    fn new(index: &'a ConstIndex) -> Self {
        Self {
            index,
            seen: RefCell::default(),
            reading: RefCell::default(),
            reached: Cell::new(usize::MAX),
            reads: Cell::new(MAX_READS),
        }
    }

    /// The value `path` names when written in `module`.
    fn resolve(&self, module: &str, path: &[String], hops: usize) -> Option<DefaultValue> {
        let name = (module.to_string(), path.to_vec());
        if let Some(known) = self.seen.borrow().get(&name) {
            return known.clone();
        }
        // Coming back to a name still being read is a cycle, which gives it no value here. ~keep
        if let Some(&depth) = self.reading.borrow().get(&name) {
            self.reached.set(self.reached.get().min(depth));
            return None;
        }
        if hops > MAX_HOPS || self.reads.get() == 0 {
            self.reached.set(0);
            return None;
        }
        self.reads.set(self.reads.get() - 1);
        let depth = self.reading.borrow().len();
        self.reading.borrow_mut().insert(name.clone(), depth);
        let outer = self.reached.replace(usize::MAX);
        let value = self.follow(module, path, hops);
        self.reading.borrow_mut().remove(&name);
        // A value read while a shallower name was open, or cut short, holds only on this route. ~keep
        let reached = self.reached.get();
        if reached >= depth {
            self.seen.borrow_mut().insert(name, value.clone());
            self.reached.set(outer);
        } else {
            self.reached.set(outer.min(reached));
        }
        value
    }

    fn follow(&self, module: &str, path: &[String], hops: usize) -> Option<DefaultValue> {
        let (head, rest) = path.split_first()?;
        if rest.is_empty() {
            return self.member(module, head, hops);
        }
        match head.as_str() {
            "crate" => self.resolve("", rest, hops + 1),
            "self" => self.resolve(module, rest, hops + 1),
            "super" => self.resolve(parent_of(module)?, rest, hops + 1),
            _ => self.resolve_named(module, path, hops),
        }
    }

    /// [`Self::resolve`] for a path that starts at a name in scope in `module`.
    fn resolve_named(&self, module: &str, path: &[String], hops: usize) -> Option<DefaultValue> {
        let (head, rest) = path.split_first()?;
        let entry = self.index.modules.get(module)?;
        if entry.children.contains(head) {
            return self.resolve(&child_path(module, head), rest, hops + 1);
        }
        let associated = match rest {
            [name] => Some(format!("{head}::{name}")),
            _ => None,
        };
        if let Some(key) = associated.as_ref().filter(|key| entry.consts.contains_key(*key)) {
            return self.member(module, key, hops);
        }
        if let Some(targets) = entry.imports.get(head) {
            return agreed(targets.iter().map(|target| {
                // `use serde;` names the external crate, not itself. ~keep
                if target.len() == 1 && target[0] == *head {
                    return None;
                }
                let full: Vec<String> = target.iter().chain(rest).cloned().collect();
                self.resolve(module, &full, hops + 1)
            }));
        }
        self.through_globs(module, path, hops)
    }

    /// `key` as `module` sees it: declared there, imported by name, or brought in by a glob.
    fn member(&self, module: &str, key: &str, hops: usize) -> Option<DefaultValue> {
        let entry = self.index.modules.get(module)?;
        let declared = entry.consts.get(key).map(Vec::as_slice).unwrap_or_default();
        let imported = entry.imports.get(key).map(Vec::as_slice).unwrap_or_default();
        if declared.is_empty() && imported.is_empty() {
            let path: Vec<String> = key.split("::").map(str::to_string).collect();
            return self.through_globs(module, &path, hops);
        }
        let self_type = key.split_once("::").map(|(owner, _)| owner);
        agreed(
            declared
                .iter()
                .map(|value| self.evaluate(module, self_type, value, hops + 1))
                .chain(imported.iter().map(|path| self.resolve(module, path, hops + 1))),
        )
    }

    /// The one value `path` has through the globs of `module`. Modules are walked once each, so
    /// modules re-exporting each other make no cycle.
    fn through_globs(&self, module: &str, path: &[String], hops: usize) -> Option<DefaultValue> {
        let mut walked = AHashSet::from([module.to_string()]);
        let mut targets = self.index.glob_targets(module);
        let mut found = None;
        let mut next = 0;
        while let Some(target) = targets.get(next).cloned() {
            next += 1;
            if !walked.insert(target.clone()) {
                continue;
            }
            // A module's own name for `path` shadows what its globs bring in. ~keep
            if !self.index.binds(&target, path) {
                targets.extend(self.index.glob_targets(&target));
                continue;
            }
            let Some(value) = self.resolve(&target, path, hops + 1) else {
                continue;
            };
            if found.as_ref().is_some_and(|earlier| *earlier != value) {
                return None;
            }
            found = Some(value);
        }
        found
    }

    fn evaluate(&self, module: &str, self_type: Option<&str>, value: &syn::Expr, hops: usize) -> Option<DefaultValue> {
        if hops > MAX_HOPS {
            return None;
        }
        match value {
            syn::Expr::Paren(syn::ExprParen { expr, .. })
            | syn::Expr::Group(syn::ExprGroup { expr, .. })
            | syn::Expr::Reference(syn::ExprReference { expr, .. }) => self.evaluate(module, self_type, expr, hops + 1),
            syn::Expr::Unary(unary) if matches!(unary.op, syn::UnOp::Neg(_)) => {
                match self.evaluate(module, self_type, &unary.expr, hops + 1)? {
                    DefaultValue::IntLiteral(v) => v.checked_neg().map(DefaultValue::IntLiteral),
                    DefaultValue::FloatLiteral(v) => Some(DefaultValue::FloatLiteral(-v)),
                    _ => None,
                }
            }
            syn::Expr::Binary(binary) => fold_binary(
                &binary.op,
                self.evaluate(module, self_type, &binary.left, hops + 1)?,
                self.evaluate(module, self_type, &binary.right, hops + 1)?,
            ),
            syn::Expr::Path(path) => {
                let segments: Vec<String> = path
                    .path
                    .segments
                    .iter()
                    .map(|segment| match self_type {
                        Some(owner) if segment.ident == "Self" => owner.to_string(),
                        _ => segment.ident.to_string(),
                    })
                    .collect();
                self.resolve(module, &segments, hops + 1)
            }
            syn::Expr::Array(array) => array
                .elems
                .iter()
                .map(|element| self.evaluate(module, self_type, element, hops + 1))
                .collect::<Option<Vec<_>>>()
                .and_then(list_value),
            _ => const_literal_value(value),
        }
    }
}

fn parent_of(module: &str) -> Option<&str> {
    if module.is_empty() {
        return None;
    }
    Some(module.rsplit_once("::").map_or("", |(parent, _)| parent))
}

/// The one value every candidate has, or `None` if any is unreadable or two differ.
fn agreed(mut candidates: impl Iterator<Item = Option<DefaultValue>>) -> Option<DefaultValue> {
    let first = candidates.next()??;
    candidates
        .all(|candidate| candidate.as_ref() == Some(&first))
        .then_some(first)
}

fn record_use(tree: &syn::UseTree, prefix: &mut Vec<String>, module: &mut Module) {
    let mut import = |alias: String, name: &syn::Ident| {
        let mut path = prefix.clone();
        if name != "self" {
            path.push(name.to_string());
        }
        module.imports.entry(alias).or_default().push(path);
    };
    match tree {
        syn::UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            record_use(&path.tree, prefix, module);
            prefix.pop();
        }
        syn::UseTree::Name(name) if name.ident == "self" => {
            if let Some(last) = prefix.last() {
                let alias = last.clone();
                module.imports.entry(alias).or_default().push(prefix.clone());
            }
        }
        syn::UseTree::Name(name) => import(name.ident.to_string(), &name.ident),
        syn::UseTree::Rename(rename) => import(rename.rename.to_string(), &rename.ident),
        syn::UseTree::Glob(_) => module.globs.push(prefix.clone()),
        syn::UseTree::Group(group) => {
            for tree in &group.items {
                record_use(tree, prefix, module);
            }
        }
    }
}
