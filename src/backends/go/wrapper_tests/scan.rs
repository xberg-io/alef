//! What the emitted Go declares.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).expect("valid pattern"));
    };
}

pattern!(TYPE, r"^type ([A-Z]\w*) (struct|interface|string|json\.RawMessage)\b");
pattern!(FIELD, r"^\s+([A-Z]\w*)\s+\S");
pattern!(CONSTANT, r#"^(?:\t|const )([A-Z]\w*)\s+([A-Z]\w*)\s*=\s*""#);
pattern!(MARKER, r"^func \((?:\w+ )?(\*?)(\w+)\) is(\w+)\(\)");
pattern!(MARSHAL, r"^func \((?:\w+ )?\*?(\w+)\) MarshalJSON\(");
pattern!(FREE, r"^func \(\w+ \*(\w+)\) Free\(\)");
pattern!(CONSTRUCTOR, r"^func ([A-Z]\w*)\(\) (?:\*(\w+)|\(\*(\w+), error\)) \{");
pattern!(DECODER, r"^func Unmarshal(\w+)\(data \[\]byte\) \((\w+), error\)");
pattern!(REGISTER, r"(?m)^func Register(\w+)\(impl (\w+)\) error");
pattern!(EXPORT, r"(?m)^//export go(\w+)");
pattern!(METHOD, r"^\t([A-Z]\w*)\(([^)]*)\)\s*(.*?)\s*$");

/// The value types, constants and handles of `binding.go`.
#[derive(Default)]
pub(super) struct Binding {
    /// Every exported type name.
    pub declared: BTreeSet<String>,
    /// Structs with a JSON encoding that are not a variant of a sealed interface.
    pub structs: BTreeSet<String>,
    pub fields: BTreeMap<String, BTreeSet<String>>,
    /// String types and their constants.
    pub enums: BTreeMap<String, Vec<String>>,
    /// Sealed interfaces and a Go expression for a value of each variant.
    pub sealed: BTreeMap<String, Vec<String>>,
    pub decoders: BTreeSet<String>,
    pub handles: BTreeSet<String>,
    pub constructors: BTreeSet<String>,
}

impl Binding {
    pub(super) fn read(source: &str) -> Self {
        let mut binding = Self::default();
        let mut structs = BTreeSet::new();
        let mut tagged = BTreeSet::new();
        let mut marshalers = BTreeSet::new();
        let mut variants = BTreeSet::new();
        let mut constructors = Vec::new();
        let mut open_struct: Option<String> = None;
        for line in source.lines() {
            if let Some(owner) = open_struct.clone() {
                if line.starts_with('}') {
                    open_struct = None;
                } else if let Some(field) = FIELD.captures(line) {
                    binding
                        .fields
                        .entry(owner.clone())
                        .or_default()
                        .insert(field[1].to_string());
                    if line.contains("json:\"") {
                        tagged.insert(owner);
                    }
                } else if line.trim_start().starts_with("ptr ") {
                    binding.handles.insert(owner);
                }
                continue;
            }
            if let Some(found) = TYPE.captures(line) {
                let name = found[1].to_string();
                binding.declared.insert(name.clone());
                match &found[2] {
                    "struct" => {
                        structs.insert(name.clone());
                        if line.trim_end().ends_with('{') {
                            open_struct = Some(name);
                        }
                    }
                    "string" => {
                        binding.enums.entry(name).or_default();
                    }
                    "interface" => {
                        binding.sealed.entry(name).or_default();
                    }
                    _ => {}
                }
            } else if let Some(found) = CONSTANT.captures(line) {
                if let Some(constants) = binding.enums.get_mut(&found[2]) {
                    constants.push(found[1].to_string());
                }
            } else if let Some(found) = MARKER.captures(line) {
                let value = if found[1].is_empty() {
                    format!("{}{{}}", &found[2])
                } else {
                    format!("&{}{{}}", &found[2])
                };
                binding.sealed.entry(found[3].to_string()).or_default().push(value);
                variants.insert(found[2].to_string());
            } else if let Some(found) = MARSHAL.captures(line) {
                marshalers.insert(found[1].to_string());
            } else if let Some(found) = FREE.captures(line) {
                binding.handles.insert(found[1].to_string());
            } else if let Some(found) = CONSTRUCTOR.captures(line) {
                let returned = found.get(2).or_else(|| found.get(3)).map_or("", |m| m.as_str());
                constructors.push((found[1].to_string(), returned.to_string()));
            } else if let Some(found) = DECODER.captures(line)
                && found[1] == found[2]
            {
                binding.decoders.insert(found[1].to_string());
            }
        }
        binding.enums.retain(|_, constants| !constants.is_empty());
        binding.sealed.retain(|_, variants| !variants.is_empty());
        binding.decoders.retain(|name| binding.sealed.contains_key(name));
        binding.structs = structs
            .into_iter()
            .filter(|name| !variants.contains(name) && !binding.handles.contains(name))
            .filter(|name| tagged.contains(name) || marshalers.contains(name))
            .collect();
        binding.constructors = constructors
            .into_iter()
            .filter(|(_, returned)| binding.handles.contains(returned))
            .map(|(name, _)| name)
            .collect();
        binding
    }

    /// Declared types no registry holds, each with the reason.
    pub(super) fn not_covered(&self) -> BTreeMap<String, String> {
        let variants: BTreeSet<&str> = self
            .sealed
            .values()
            .flatten()
            .map(|value| value.trim_start_matches('&').trim_end_matches("{}"))
            .collect();
        self.declared
            .iter()
            .filter(|name| {
                !self.structs.contains(*name)
                    && !self.enums.contains_key(*name)
                    && !self.sealed.contains_key(*name)
                    && !self.handles.contains(*name)
                    && !variants.contains(name.as_str())
            })
            .map(|name| (name.clone(), "no JSON wire encoding, constants or variants".to_string()))
            .collect()
    }
}

/// One plugin trait of `trait_bridges.go`.
pub(super) struct Bridge {
    pub name: String,
    pub methods: Vec<Method>,
    /// Methods with an exported callback.
    pub exports: BTreeSet<String>,
    pub free_string: bool,
    pub wrapped: bool,
    pub clear: bool,
    pub list: bool,
}

pub(super) struct Method {
    pub name: String,
    pub parameters: Vec<String>,
    pub results: Vec<String>,
}

impl Method {
    /// The stub's implementation: record what arrived and answer with sample values.
    pub(super) fn stub(&self, bridge: &str) -> String {
        let name = &self.name;
        let parameters: Vec<String> = self
            .parameters
            .iter()
            .enumerate()
            .map(|(i, ty)| format!("a{i} {ty}"))
            .collect();
        let mut body = String::new();
        if name != "Name" && name != "Version" {
            let mut recorded = vec![format!("\"{name}\"")];
            recorded.extend(self.parameters.iter().enumerate().map(|(i, ty)| {
                let deref = if ty.starts_with('*') { "*" } else { "" };
                format!("{deref}a{i}")
            }));
            body.push_str(&format!("\ts.record({})\n", recorded.join(", ")));
        }
        for (i, ty) in self.parameters.iter().enumerate() {
            if let Some(target) = ty.strip_prefix('*') {
                body.push_str(&format!("\t*a{i} = alefSeeded[{target}]()\n"));
            }
        }
        let values: Vec<String> = self
            .results
            .iter()
            .map(|ty| match ty.as_str() {
                "error" => "s.err".to_string(),
                _ if name == "Name" => "s.name".to_string(),
                _ => format!("alefSample[{ty}]()"),
            })
            .collect();
        if !values.is_empty() {
            body.push_str(&format!("\treturn {}\n", values.join(", ")));
        }
        let results = match self.results.as_slice() {
            [] => String::new(),
            [one] => format!(" {one}"),
            many => format!(" ({})", many.join(", ")),
        };
        format!(
            "\nfunc (s *alefStub{bridge}) {name}({}){results} {{\n{body}}}\n",
            parameters.join(", ")
        )
    }
}

fn parameter_types(list: &str) -> Vec<String> {
    let mut types = Vec::new();
    let mut shared = String::new();
    for parameter in list.split(',').map(str::trim).filter(|p| !p.is_empty()).rev() {
        if let Some((_, ty)) = parameter.split_once(' ') {
            shared = ty.trim().to_string();
        }
        types.push(shared.clone());
    }
    types.reverse();
    types
}

fn interface_methods(source: &str, interface: &str) -> Vec<Method> {
    let opening = format!("type {interface} interface {{");
    source
        .lines()
        .skip_while(|line| *line != opening)
        .skip(1)
        .take_while(|line| !line.starts_with('}'))
        .filter_map(|line| METHOD.captures(line))
        .map(|found| Method {
            name: found[1].to_string(),
            parameters: parameter_types(&found[2]),
            results: found[3]
                .trim_matches(['(', ')'])
                .split(',')
                .map(str::trim)
                .filter(|ty| !ty.is_empty())
                .map(str::to_string)
                .collect(),
        })
        .collect()
}

/// The plugin traits `source` registers, with the registry functions `binding` adds for them.
pub(super) fn bridges(source: &str, binding: &str) -> anyhow::Result<Vec<Bridge>> {
    let names: BTreeSet<String> = REGISTER
        .captures_iter(source)
        .filter(|found| found[1] == found[2])
        .map(|found| found[1].to_string())
        .collect();
    let mut bridges = Vec::new();
    for name in &names {
        let mut methods = interface_methods(source, name);
        let providers: Vec<String> = source
            .lines()
            .filter_map(|line| line.strip_prefix("type ")?.strip_suffix(" interface {"))
            .filter(|interface| interface.starts_with(name.as_str()) && interface.ends_with("Provider"))
            .map(str::to_string)
            .collect();
        for provider in providers {
            methods.extend(interface_methods(source, &provider));
        }
        let mut exports = BTreeSet::new();
        let mut free_string = false;
        for found in EXPORT.captures_iter(source) {
            let export = &found[1];
            // The longest trait name wins, so `Foo` does not claim the callbacks of `FooBar`.
            let owner = names
                .iter()
                .filter(|n| export.starts_with(n.as_str()))
                .max_by_key(|n| n.len());
            if owner != Some(name) {
                continue;
            }
            match &export[name.len()..] {
                "FreeString" => free_string = true,
                "FreeUserData" => {}
                method => {
                    anyhow::ensure!(
                        methods.iter().any(|m| m.name == method),
                        "Go wrapper tests: callback go{export} has no method in the {name} interfaces"
                    );
                    exports.insert(method.to_string());
                }
            }
        }
        let declares = |signature: String| source.contains(&signature) || binding.contains(&signature);
        bridges.push(Bridge {
            wrapped: declares(format!("func New{name}Bridge(")),
            clear: declares(format!("func Clear{name}s() error")),
            list: declares(format!("func List{name}s() ([]string, error)")),
            name: name.clone(),
            methods,
            exports,
            free_string,
        });
    }
    Ok(bridges)
}
