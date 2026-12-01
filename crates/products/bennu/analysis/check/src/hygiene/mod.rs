//! Code hygiene: the mistakes that compile and run, and are wrong anyway — two objects compared by reference, an
//! immutable value's result thrown away, `equals` without `hashCode`, a stream or a connection never closed, an exception
//! swallowed, a collection changed while it is walked, a format string and its arguments that disagree, a lock that is
//! not one.
//!
//! All are warnings, each a check of its own in `[inspections]` (on, off, or another level per project), and each said
//! only where the code in front of the reader proves it: a type the inference cannot settle, a name that could be
//! another kind of thing, a use that could hand ownership elsewhere — and nothing is said.

pub mod concurrent_modification;
pub mod equals_hashcode;
pub mod format_args;
pub mod ignored_result;
pub mod reference_equality;
pub mod swallowed_exception;
pub mod sync_lock;
pub mod unclosed_resource;

/// A resolver that knows the JDK value types the typed checks read, for their tests.
#[cfg(test)]
pub(crate) mod test_resolver {
    use std::collections::HashMap;
    use std::sync::Arc;

    use bennu_java::prelude::{ClassFlags, ClassMembers, Import, TypeRef, TypeResolver};

    pub struct Jdk {
        members: HashMap<String, ClassMembers>,
        simple: HashMap<String, String>,
    }

    impl TypeResolver for Jdk {
        fn members_of(&self, binary: &str) -> Option<Arc<ClassMembers>> {
            self.members.get(binary).cloned().map(Arc::new)
        }
        fn resolve_simple_name(&self, name: &str, _: &[Import]) -> Option<String> {
            self.simple.get(name).cloned()
        }
    }

    pub fn jdk() -> Jdk {
        let mut members = HashMap::new();
        let mut simple = HashMap::new();
        for binary in [
            "java/lang/Object", "java/lang/String", "java/lang/Integer", "java/lang/Long", "java/lang/Boolean", "java/lang/Double",
            "java/math/BigDecimal", "java/math/BigInteger", "java/time/LocalDate", "java/util/Optional", "java/util/UUID",
            "java/util/stream/Stream", "java/util/List", "com/example/Order", "com/example/Status",
        ] {
            let is_final = !matches!(binary, "java/lang/Object" | "com/example/Order");
            let is_interface = matches!(binary, "java/util/stream/Stream" | "java/util/List");
            let is_enum = binary == "com/example/Status";
            members.insert(
                binary.to_string(),
                ClassMembers {
                    superclass: (binary != "java/lang/Object").then(|| TypeRef::simple("java/lang/Object")),
                    interfaces: Vec::new(),
                    methods: Vec::new(),
                    fields: Vec::new(),
                    flags: ClassFlags { is_final, is_interface, is_enum, ..Default::default() },
                    type_params: Vec::new(),
                },
            );
            simple.insert(binary.rsplit('/').next().unwrap().to_string(), binary.to_string());
        }
        Jdk { members, simple }
    }
}
