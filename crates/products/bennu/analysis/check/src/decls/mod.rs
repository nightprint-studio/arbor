//! Declaration legality: modifiers, duplicates and redeclarations, constructors, initialization, unused members.

pub mod constructors;
pub mod ctor_before;
pub mod ctor_checks;
pub mod ctor_recursion;
pub mod declarations;
pub mod duplicates;
pub mod lombok_ctor;
pub mod lombok_all_args;
pub mod lombok_misuse;
pub mod enum_rules;
pub mod erasure_clash;
pub mod forward_ref;
pub mod generic_override;
pub mod iface_dup;
pub mod legacy_nesting;
pub mod init_checks;
pub mod anonymous_interface;
pub mod local_class;
pub mod local_record;
pub mod method_body;
pub mod record_ctor;
pub mod redeclaration;
pub mod self_ref;
pub mod unused_member;
