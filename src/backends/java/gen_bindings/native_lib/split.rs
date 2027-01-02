//! Keeps `NativeLib`'s static initializer inside the JVM's 64 KiB method size limit.

/// Above this many handles, each one is linked by a method of its own. A handle initialized in
/// place costs a couple of hundred bytes of the static initializer at most. ~keep
const INLINE_HANDLE_LIMIT: usize = 256;

const DECLARATION: &str = "static final MethodHandle ";

/// Move the initializer of every handle field of a large class into a private static method, which
/// leaves the static initializer a call and a store per handle.
pub(super) fn split_handle_initializers(class_body: String) -> String {
    if class_body.matches(DECLARATION).count() <= INLINE_HANDLE_LIMIT {
        return class_body;
    }
    let mut out = String::with_capacity(class_body.len() + class_body.len() / 8);
    let mut rest = class_body.as_str();
    while let Some(start) = rest.find(DECLARATION) {
        let (head, declaration) = rest.split_at(start);
        out.push_str(head);
        let Some((name, initializer)) = declaration[DECLARATION.len()..].split_once('=') else {
            rest = declaration;
            break;
        };
        let Some(end) = statement_end(initializer) else {
            rest = declaration;
            break;
        };
        let name = name.trim();
        let expression = initializer[..end].trim_start();
        out.push_str(&format!(
            "{DECLARATION}{name} = link{name}();\n\n    private static MethodHandle link{name}() {{\n        \
             return {expression};\n    }}"
        ));
        rest = &initializer[end + 1..];
    }
    out.push_str(rest);
    out
}

/// The byte offset of the `;` that ends the Java statement starting at `source`, skipping string
/// literals, line comments and anything bracketed.
fn statement_end(source: &str) -> Option<usize> {
    let mut depth = 0_usize;
    let mut characters = source.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        match character {
            '"' => {
                while let Some((_, inner)) = characters.next() {
                    match inner {
                        '\\' => {
                            characters.next();
                        }
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '/' if characters.peek().is_some_and(|&(_, next)| next == '/') => {
                characters.by_ref().find(|&(_, next)| next == '\n');
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.checked_sub(1)?,
            ';' if depth == 0 => return Some(index),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class_with(handles: usize) -> String {
        (0..handles)
            .map(|index| {
                format!(
                    "    static final MethodHandle H{index} = LIB.find(\"f{index};\")\n        \
                     // fallback; (\n        .orElse(null);\n"
                )
            })
            .collect()
    }

    #[test]
    fn a_small_class_is_left_as_it_is() {
        let class = class_with(INLINE_HANDLE_LIMIT);
        assert_eq!(split_handle_initializers(class.clone()), class);
    }

    #[test]
    fn every_handle_of_a_large_class_is_linked_by_its_own_method() {
        let split = split_handle_initializers(class_with(INLINE_HANDLE_LIMIT + 1));
        assert_eq!(
            split.matches("private static MethodHandle linkH").count(),
            INLINE_HANDLE_LIMIT + 1
        );
        assert!(
            split.contains(
                "static final MethodHandle H0 = linkH0();\n\n    private static MethodHandle linkH0() {\n        \
                 return LIB.find(\"f0;\")\n        // fallback; (\n        .orElse(null);\n    }\n"
            ),
            "{split}"
        );
    }
}
