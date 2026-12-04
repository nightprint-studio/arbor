//! What a class file can be swapped for, decided before the VM is asked.
//!
//! `RedefineClasses` replaces a loaded class with new bytes and refuses the whole call when the
//! new class differs in the wrong way — and the refusal is one error code for the whole batch.
//! Asking per class is cheap; knowing *beforehand* why a class will be refused is what lets a
//! panel say "this one changed its fields, restart" instead of failing after the click.
//!
//! The rule HotSpot applies, and so this module: the new class may change the **bodies** of its
//! methods and nothing else — unless the VM says it can do more (`canAddMethod`,
//! `canUnrestrictedlyRedefineClasses`). This reads only what that rule looks at: name, super,
//! interfaces, modifiers, fields and methods. It does not read a method's bytecode — whether a
//! body changed is what the file's own bytes say (the caller compares them).

use std::fmt;

use crate::mutate::Capabilities;

/// A class file reduced to what the redefinition rule compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassShape {
    /// Internal name, `com/acme/Order`.
    pub name: String,
    pub super_name: Option<String>,
    pub interfaces: Vec<String>,
    pub access: u16,
    /// `(name, descriptor, access)`, in file order.
    pub fields: Vec<Member>,
    pub methods: Vec<Member>,
}

/// A field or a method, as the rule sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    pub descriptor: String,
    pub access: u16,
}

impl ClassShape {
    /// The JNI signature the VM names the class by, `Lcom/acme/Order;`.
    pub fn signature(&self) -> String {
        format!("L{};", self.name)
    }

    /// The name a person reads, `com.acme.Order`.
    pub fn dotted(&self) -> String {
        self.name.replace('/', ".")
    }
}

/// One reason a class cannot be swapped on this VM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocker {
    /// The class gained a method (a lambda is one) and the VM cannot add methods.
    MethodAdded(String),
    /// The class lost a method.
    MethodRemoved(String),
    /// A method changed its modifiers (`static`, visibility…).
    MethodModifiers(String),
    FieldAdded(String),
    FieldRemoved(String),
    FieldChanged(String),
    /// The superclass or an interface changed.
    Hierarchy,
    /// The class's own modifiers changed.
    ClassModifiers,
}

impl fmt::Display for Blocker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Blocker::MethodAdded(m) => write!(f, "adds the method {m} (this VM cannot add methods to a loaded class)"),
            Blocker::MethodRemoved(m) => write!(f, "removes the method {m}"),
            Blocker::MethodModifiers(m) => write!(f, "changes the modifiers of the method {m}"),
            Blocker::FieldAdded(n) => write!(f, "adds the field {n}"),
            Blocker::FieldRemoved(n) => write!(f, "removes the field {n}"),
            Blocker::FieldChanged(n) => write!(f, "changes the type or modifiers of the field {n}"),
            Blocker::Hierarchy => write!(f, "changes its superclass or its interfaces"),
            Blocker::ClassModifiers => write!(f, "changes its own modifiers"),
        }
    }
}

/// Every reason `new` cannot replace `old` on a VM with `caps`. Empty: the swap is allowed.
pub fn blockers(old: &ClassShape, new: &ClassShape, caps: &Capabilities) -> Vec<Blocker> {
    let free = caps.can_unrestrictedly_redefine;
    let mut found = Vec::new();

    if !free && (old.super_name != new.super_name || old.interfaces != new.interfaces) {
        found.push(Blocker::Hierarchy);
    }
    if !free && old.access != new.access {
        found.push(Blocker::ClassModifiers);
    }
    if !free {
        member_blockers(&old.fields, &new.fields, &mut found, FieldKind);
    }
    member_blockers(&old.methods, &new.methods, &mut found, MethodKind { can_add: caps.can_add_method || free, free });
    found
}

trait Kind {
    fn added(&self, m: &Member) -> Option<Blocker>;
    fn removed(&self, m: &Member) -> Option<Blocker>;
    fn changed(&self, old: &Member, new: &Member) -> Option<Blocker>;
}

struct FieldKind;

impl Kind for FieldKind {
    fn added(&self, m: &Member) -> Option<Blocker> {
        Some(Blocker::FieldAdded(m.name.clone()))
    }
    fn removed(&self, m: &Member) -> Option<Blocker> {
        Some(Blocker::FieldRemoved(m.name.clone()))
    }
    fn changed(&self, old: &Member, new: &Member) -> Option<Blocker> {
        (old.access != new.access || old.descriptor != new.descriptor).then(|| Blocker::FieldChanged(new.name.clone()))
    }
}

struct MethodKind {
    can_add: bool,
    free: bool,
}

impl Kind for MethodKind {
    fn added(&self, m: &Member) -> Option<Blocker> {
        (!self.can_add).then(|| Blocker::MethodAdded(label(m)))
    }
    fn removed(&self, m: &Member) -> Option<Blocker> {
        (!self.free).then(|| Blocker::MethodRemoved(label(m)))
    }
    fn changed(&self, old: &Member, new: &Member) -> Option<Blocker> {
        (!self.free && old.access != new.access).then(|| Blocker::MethodModifiers(label(new)))
    }
}

/// A field is identified by name alone (its type changing is a change, not an add + remove);
/// a method by name and descriptor (an overload is another method).
fn key(m: &Member, by_descriptor: bool) -> (String, String) {
    (m.name.clone(), if by_descriptor { m.descriptor.clone() } else { String::new() })
}

fn label(m: &Member) -> String {
    format!("{}{}", m.name, m.descriptor)
}

fn member_blockers<K: Kind>(old: &[Member], new: &[Member], out: &mut Vec<Blocker>, kind: K) {
    // Fields compare by name, methods by name + descriptor: told apart by whether the
    // descriptor would make two members distinct, which is a method-only fact.
    let by_descriptor = old.iter().chain(new).any(|m| m.descriptor.starts_with('('));
    for n in new {
        match old.iter().find(|o| key(o, by_descriptor) == key(n, by_descriptor)) {
            None => out.extend(kind.added(n)),
            Some(o) if o.descriptor != n.descriptor || o.access != n.access => out.extend(kind.changed(o, n)),
            Some(_) => {}
        }
    }
    for o in old {
        if !new.iter().any(|n| key(n, by_descriptor) == key(o, by_descriptor)) {
            out.extend(kind.removed(o));
        }
    }
}

/// Read the shape out of a class file. `None` for anything that is not one (wrong magic,
/// truncated, a constant-pool tag this reader does not know).
pub fn parse_shape(bytes: &[u8]) -> Option<ClassShape> {
    let mut r = Cursor { bytes, at: 0 };
    if r.u32()? != 0xCAFE_BABE {
        return None;
    }
    r.skip(4)?; // minor, major
    let pool = read_pool(&mut r)?;
    let access = r.u16()?;
    let name = pool.class_name(r.u16()?)?;
    let super_index = r.u16()?;
    let super_name = if super_index == 0 { None } else { Some(pool.class_name(super_index)?) };
    let interfaces = (0..r.u16()?).map(|_| pool.class_name(r.u16()?)).collect::<Option<Vec<_>>>()?;
    let fields = read_members(&mut r, &pool)?;
    let methods = read_members(&mut r, &pool)?;
    Some(ClassShape { name, super_name, interfaces, access, fields, methods })
}

enum Entry {
    Utf8(String),
    Class(u16),
    Other,
}

struct Pool(Vec<Entry>);

impl Pool {
    fn utf8(&self, i: u16) -> Option<String> {
        match self.0.get(i as usize)? {
            Entry::Utf8(s) => Some(s.clone()),
            _ => None,
        }
    }
    fn class_name(&self, i: u16) -> Option<String> {
        match self.0.get(i as usize)? {
            Entry::Class(n) => self.utf8(*n),
            _ => None,
        }
    }
}

fn read_pool(r: &mut Cursor) -> Option<Pool> {
    let count = r.u16()? as usize;
    // Index 0 is unused; a long/double takes two slots, the second never referenced.
    let mut entries = Vec::with_capacity(count);
    entries.push(Entry::Other);
    while entries.len() < count {
        let tag = r.u8()?;
        let (entry, slots) = match tag {
            1 => {
                let len = r.u16()? as usize;
                (Entry::Utf8(decode_modified_utf8(r.take(len)?)), 1)
            }
            7 => (Entry::Class(r.u16()?), 1),
            8 | 16 | 19 | 20 => {
                r.skip(2)?;
                (Entry::Other, 1)
            }
            3 | 4 | 9 | 10 | 11 | 12 | 17 | 18 => {
                r.skip(4)?;
                (Entry::Other, 1)
            }
            5 | 6 => {
                r.skip(8)?;
                (Entry::Other, 2)
            }
            15 => {
                r.skip(3)?;
                (Entry::Other, 1)
            }
            _ => return None,
        };
        entries.push(entry);
        if slots == 2 {
            entries.push(Entry::Other);
        }
    }
    Some(Pool(entries))
}

fn read_members(r: &mut Cursor, pool: &Pool) -> Option<Vec<Member>> {
    let count = r.u16()?;
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let access = r.u16()?;
        let name = pool.utf8(r.u16()?)?;
        let descriptor = pool.utf8(r.u16()?)?;
        for _ in 0..r.u16()? {
            r.skip(2)?; // attribute name
            let len = r.u32()? as usize;
            r.skip(len)?;
        }
        out.push(Member { name, descriptor, access });
    }
    Some(out)
}

/// Names in a class file are "modified UTF-8"; for the identifiers a class declares it is
/// plain UTF-8, and a lossy decode is the honest fallback for the rest (a NUL, a surrogate).
fn decode_modified_utf8(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let slice = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.take(n).map(|_| ())
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A class file built by hand: only what `parse_shape` reads, attributes empty.
    struct Build {
        pool: Vec<Vec<u8>>,
    }

    impl Build {
        fn new() -> Self {
            Build { pool: Vec::new() }
        }
        fn utf8(&mut self, s: &str) -> u16 {
            let mut e = vec![1u8];
            e.extend((s.len() as u16).to_be_bytes());
            e.extend(s.as_bytes());
            self.pool.push(e);
            self.pool.len() as u16
        }
        fn class(&mut self, s: &str) -> u16 {
            let n = self.utf8(s);
            let mut e = vec![7u8];
            e.extend(n.to_be_bytes());
            self.pool.push(e);
            self.pool.len() as u16
        }
        fn members(&mut self, ms: &[(&str, &str, u16)]) -> Vec<u8> {
            let mut out = (ms.len() as u16).to_be_bytes().to_vec();
            for (n, d, a) in ms {
                let (n, d) = (self.utf8(n), self.utf8(d));
                out.extend(a.to_be_bytes());
                out.extend(n.to_be_bytes());
                out.extend(d.to_be_bytes());
                out.extend(0u16.to_be_bytes());
            }
            out
        }
    }

    fn class_file(name: &str, fields: &[(&str, &str, u16)], methods: &[(&str, &str, u16)]) -> Vec<u8> {
        let mut b = Build::new();
        let this = b.class(name);
        let sup = b.class("java/lang/Object");
        let iface = b.class("java/io/Serializable");
        let fields = b.members(fields);
        let methods = b.members(methods);
        let mut out = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 61];
        out.extend((b.pool.len() as u16 + 1).to_be_bytes());
        for e in &b.pool {
            out.extend(e);
        }
        out.extend(0x21u16.to_be_bytes());
        out.extend(this.to_be_bytes());
        out.extend(sup.to_be_bytes());
        out.extend(1u16.to_be_bytes());
        out.extend(iface.to_be_bytes());
        out.extend(fields);
        out.extend(methods);
        out.extend(0u16.to_be_bytes());
        out
    }

    fn shape(fields: &[(&str, &str, u16)], methods: &[(&str, &str, u16)]) -> ClassShape {
        parse_shape(&class_file("com/acme/Order", fields, methods)).unwrap()
    }

    fn stock() -> Capabilities {
        Capabilities { can_redefine_classes: true, ..Capabilities::default() }
    }

    #[test]
    fn a_class_file_reads_as_its_shape() {
        let s = shape(&[("total", "I", 2)], &[("pay", "()V", 1)]);
        assert_eq!(s.dotted(), "com.acme.Order");
        assert_eq!(s.signature(), "Lcom/acme/Order;");
        assert_eq!(s.super_name.as_deref(), Some("java/lang/Object"));
        assert_eq!(s.interfaces, vec!["java/io/Serializable"]);
        assert_eq!(s.fields.len(), 1);
        assert_eq!(s.methods[0].descriptor, "()V");
    }

    #[test]
    fn something_that_is_not_a_class_file_reads_as_none() {
        assert!(parse_shape(b"not a class").is_none());
        let mut cut = class_file("a/B", &[], &[]);
        cut.truncate(20);
        assert!(parse_shape(&cut).is_none());
    }

    #[test]
    fn a_changed_body_is_the_same_shape_and_nothing_blocks_it() {
        let a = shape(&[("total", "I", 2)], &[("pay", "()V", 1)]);
        assert!(blockers(&a, &a.clone(), &stock()).is_empty());
    }

    #[test]
    fn a_new_method_blocks_a_stock_vm_and_not_one_that_can_add() {
        let old = shape(&[], &[("pay", "()V", 1)]);
        let new = shape(&[], &[("pay", "()V", 1), ("refund", "()V", 1)]);
        assert_eq!(blockers(&old, &new, &stock()), vec![Blocker::MethodAdded("refund()V".into())]);
        let adding = Capabilities { can_add_method: true, ..stock() };
        assert!(blockers(&old, &new, &adding).is_empty());
    }

    #[test]
    fn an_overload_is_another_method_not_a_changed_one() {
        let old = shape(&[], &[("pay", "()V", 1)]);
        let new = shape(&[], &[("pay", "(I)V", 1)]);
        let found = blockers(&old, &new, &stock());
        assert!(found.contains(&Blocker::MethodAdded("pay(I)V".into())));
        assert!(found.contains(&Blocker::MethodRemoved("pay()V".into())));
    }

    #[test]
    fn a_field_change_blocks_unless_the_vm_redefines_without_limits() {
        let old = shape(&[("total", "I", 2)], &[]);
        let new = shape(&[("total", "I", 2), ("tax", "I", 2)], &[]);
        assert_eq!(blockers(&old, &new, &stock()), vec![Blocker::FieldAdded("tax".into())]);
        let free = Capabilities { can_unrestrictedly_redefine: true, ..stock() };
        assert!(blockers(&old, &new, &free).is_empty());
    }

    #[test]
    fn a_method_going_static_is_a_modifier_change() {
        let old = shape(&[], &[("pay", "()V", 1)]);
        let new = shape(&[], &[("pay", "()V", 9)]);
        assert_eq!(blockers(&old, &new, &stock()), vec![Blocker::MethodModifiers("pay()V".into())]);
    }

    #[test]
    fn a_blocker_reads_as_a_sentence() {
        assert_eq!(Blocker::Hierarchy.to_string(), "changes its superclass or its interfaces");
    }
}
