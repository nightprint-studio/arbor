//! The strings an enum's constants are built with, read off its class file: `AMMINISTRATIVA("Amministrativa", "FS11")`
//! leaves `"Amministrativa"` and `"FS11"` in the static initializer, loaded just before the constant is stored.
//!
//! What a command needs to find a constant by the code it carries (`lista comunicazioni FS11`) when the enum lives in a
//! jar: the source is not there, the bytecode of `<clinit>` is. A separate lookup, like the constants and the
//! annotations, asked for the few enums a project's commands name.

use cafebabe::attributes::AttributeData;
use cafebabe::bytecode::Opcode;
use cafebabe::constant_pool::{LiteralConstant, Loadable};
use cafebabe::parse_class;

/// Per constant, the string literals its construction loads, in order — the constant's own name (passed to `Enum`)
/// left out. Empty for a class that is not an enum, or whose initializer cannot be read.
pub fn enum_constant_strings(bytes: &[u8]) -> Vec<(String, Vec<String>)> {
    let Ok(class) = parse_class(bytes) else { return Vec::new() };
    let this = class.this_class.to_string();
    let own_type = format!("L{this};");
    let Some(clinit) = class.methods.iter().find(|m| m.name == "<clinit>") else { return Vec::new() };
    let Some(code) = clinit.attributes.iter().find_map(|a| match &a.data {
        AttributeData::Code(c) => c.bytecode.as_ref(),
        _ => None,
    }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    for (_, op) in &code.opcodes {
        match op {
            // a new constant starts: the enum itself, or the class of a constant with a body (`Outer$1`)
            Opcode::New(class_name) if *class_name == this || class_name.starts_with(&format!("{this}$")) => pending.clear(),
            Opcode::Ldc(Loadable::LiteralConstant(LiteralConstant::String(s))) | Opcode::LdcW(Loadable::LiteralConstant(LiteralConstant::String(s))) => {
                pending.push(s.to_string());
            }
            Opcode::Putstatic(field) if field.class_name == this && field.name_and_type.descriptor == own_type => {
                let name = field.name_and_type.name.to_string();
                let strings: Vec<String> = pending.drain(..).filter(|s| *s != name).collect();
                out.push((name, strings));
            }
            _ => {}
        }
    }
    out
}

/// [`enum_constant_strings`] of the class `binary_name` served by `source`.
pub fn enum_constant_strings_of(source: &dyn crate::source::ClassSource, binary_name: &str) -> Vec<(String, Vec<String>)> {
    match source.class_bytes(binary_name) {
        Ok(Some(bytes)) => enum_constant_strings(&bytes),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A class file built by hand: `enum E { A("Alpha", "FS11"), B("Beta", "FS12") }` as javac compiles its `<clinit>`:
    /// `new E; dup; ldc "A"; iconst_0; ldc "Alpha"; ldc "FS11"; invokespecial; putstatic E.A` and so on.
    fn enum_class() -> Vec<u8> {
        let mut cp: Vec<Vec<u8>> = Vec::new();
        let utf8 = |s: &str| {
            let mut v = vec![1u8];
            v.extend_from_slice(&(s.len() as u16).to_be_bytes());
            v.extend_from_slice(s.as_bytes());
            v
        };
        let u2 = |n: u16| n.to_be_bytes().to_vec();
        // 1 "E"  2 Class(1)  3 "java/lang/Enum"  4 Class(3)
        cp.push(utf8("E"));
        cp.push([vec![7u8], u2(1)].concat());
        cp.push(utf8("java/lang/Enum"));
        cp.push([vec![7u8], u2(3)].concat());
        // 5..8: "A" "Alpha" "FS11" String(5) String(6) String(7) → 8 9 10
        for s in ["A", "Alpha", "FS11"] {
            cp.push(utf8(s));
        }
        for i in [5u16, 6, 7] {
            cp.push([vec![8u8], u2(i)].concat());
        }
        // 11 "LE;"  12 NameAndType(5, 11)  13 Fieldref(2, 12)
        cp.push(utf8("LE;"));
        cp.push([vec![12u8], u2(5), u2(11)].concat());
        cp.push([vec![9u8], u2(2), u2(12)].concat());
        // 14 "<clinit>" 15 "()V" 16 "Code"
        cp.push(utf8("<clinit>"));
        cp.push(utf8("()V"));
        cp.push(utf8("Code"));
        // B: 17 "B" 18 "Beta" 19 "FS12" 20-22 Strings 23 NameAndType(17, 11) 24 Fieldref(2, 23)
        for s in ["B", "Beta", "FS12"] {
            cp.push(utf8(s));
        }
        for i in [17u16, 18, 19] {
            cp.push([vec![8u8], u2(i)].concat());
        }
        cp.push([vec![12u8], u2(17), u2(11)].concat());
        cp.push([vec![9u8], u2(2), u2(23)].concat());
        let code: Vec<u8> = [
            vec![0xbb], u2(2), vec![0x59, 0x12, 8, 0x03, 0x12, 9, 0x12, 10, 0x57, 0x57, 0x57, 0x57, 0xb3], u2(13),
            vec![0xbb], u2(2), vec![0x59, 0x12, 20, 0x04, 0x12, 21, 0x12, 22, 0x57, 0x57, 0x57, 0x57, 0xb3], u2(24),
            vec![0xb1],
        ]
        .concat();
        let mut out = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 52];
        out.extend(u2(cp.len() as u16 + 1));
        for e in &cp {
            out.extend(e);
        }
        out.extend(u2(0x4031)); // public final super enum
        out.extend(u2(2)); // this
        out.extend(u2(4)); // super
        out.extend(u2(0)); // interfaces
        out.extend(u2(0)); // fields
        out.extend(u2(1)); // methods
        out.extend(u2(0x0008)); // static
        out.extend(u2(14));
        out.extend(u2(15));
        out.extend(u2(1)); // one attribute: Code
        out.extend(u2(16));
        let body: Vec<u8> = [u2(6), u2(0), (code.len() as u32).to_be_bytes().to_vec(), code, u2(0), u2(0)].concat();
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
        out.extend(u2(0)); // class attributes
        out
    }

    #[test]
    fn the_strings_each_constant_is_built_with() {
        let got = enum_constant_strings(&enum_class());
        assert_eq!(got, vec![("A".to_string(), vec!["Alpha".to_string(), "FS11".to_string()]), ("B".to_string(), vec!["Beta".to_string(), "FS12".to_string()])]);
    }

    #[test]
    fn not_a_class_file_is_nothing() {
        assert!(enum_constant_strings(b"not a class").is_empty());
    }
}
