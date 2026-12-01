//! `CheckId` — the typed catalog of validation KINDS, the way IntelliJ's `JavaErrorKinds` names every
//! error it can raise. Each variant maps to a stable kebab-case `code()` (which rides on the wire
//! [`Diagnostic::code`]) and a default `severity()`. Centralising the kinds here means:
//!
//!   * the FE / settings can group, suppress or re-severity a rule by its `code`;
//!   * a future quick-fix registry can key off the kind instead of matching message text;
//!   * message wording and severity for a kind live in ONE place, not scattered across 50-odd modules.
//!
//! Construction goes through [`CheckId::at`] / [`CheckId::span`], so the emitting check writes
//! `CheckId::UnknownMember.at(node, msg)` and the `code` + `severity` are filled from the catalog — a
//! check can never disagree with itself on either. Diagnostics not yet migrated to a `CheckId` carry an
//! empty `code` (still valid); they're being moved over incrementally.

use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

/// The kind of a diagnostic. Every variant has a stable [`code`](CheckId::code) and a default
/// [`severity`](CheckId::severity). Add a variant here when a check gains a new distinct kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckId {
    // ── members & calls ─────────────────────────────────────────────────────────
    /// A method that doesn't exist on the receiver's inferred type.
    UnknownMember,
    /// A field that doesn't exist on the receiver's inferred type.
    UnknownField,
    /// A call / `new` whose argument count matches no overload.
    WrongArgumentCount,
    /// An argument whose type can't bind to the parameter.
    ArgumentType,
    /// A `super.method()` whose name exists nowhere in the super-hierarchy.
    UnresolvedSuperMethod,
    /// A bare call `foo()` whose name binds to nothing (javac's "cannot find symbol: method").
    /// The receiver-less half of `cannot find symbol`; [`Self::UnknownMember`] is the other half.
    UnresolvedCall,

    // ── types ───────────────────────────────────────────────────────────────────
    /// A written type name (in a type position) the resolver can't resolve.
    UnresolvedType,
    /// A bare value identifier that resolves to nothing (javac's "cannot find symbol: variable").
    UnresolvedSymbol,
    /// A generic type given the wrong number of type arguments (`List<A, B>`).
    WrongTypeArgumentCount,
    /// A raw `Optional` (no type argument) in a method return / field / local declaration.
    /// Causes javac's "cannot infer type-variable(s)" at every `.flatMap()` / `.map()` call site.
    RawOptional,
    /// `Optional.flatMap` / `Stream.flatMap` whose lambda returns a plain value instead of an `Optional` /
    /// `Stream` — javac's "cannot infer type-variable(s) U" (`map` was meant).
    FlatMapReturn,
    /// An inconvertible cast, or an assignment / return of an incompatible type.
    IncompatibleType,
    /// A lossy primitive narrowing without a cast (`int x = aLong`).
    LossyConversion,
    /// A control-flow condition (`if`/`while`/`?:`) whose type definitely isn't `boolean`.
    NonBooleanCondition,
    /// An operator applied to operand types it is not defined for (`"a" - "b"`, `name == 1`).
    BadOperand,

    // ── exceptions ──────────────────────────────────────────────────────────────
    /// A checked exception thrown / called that isn't caught or declared.
    UnhandledCheckedException,

    // ── enum ────────────────────────────────────────────────────────────────────
    /// A `switch` EXPRESSION over an enum that leaves some constant uncovered and has no `default`.
    NonExhaustiveEnumSwitch,
    /// A `case` label whose literal type can never match the selector's (`case 1` on an enum).
    IncompatibleCaseLabel,
    /// A `case` label naming something that isn't a constant of the selector's enum.
    UnknownEnumCaseLabel,

    // ── data flow ───────────────────────────────────────────────────────────────
    // The first checks that follow a VALUE rather than reading a declaration. See `crate::flow::dataflow`
    // for the model and for why it is deliberately a small one.
    /// A member reached on a local that is definitely `null` at that point.
    NullDereference,
    /// A condition whose answer is already known — a null check on something definitely non-null.
    ConstantCondition,
    /// A value assigned to a local and overwritten before anything reads it.
    DeadStore,
    /// A loop nothing in it can end: its condition reads locals it never changes, or a `while (true)` that only spins.
    InfiniteLoop,
    /// A branch that never runs: a condition the one around it contradicts, one repeated in an `else if` chain, `a && !a`.
    DeadBranch,
    /// A member reached on a local the code itself says may be `null` (a check whose null case falls through,
    /// `orElse(null)`, a `@Nullable` parameter).
    PossibleNullDereference,

    // ── hygiene ────────────────────────────────────────────────────────────────
    // Code that compiles and runs, and is wrong anyway. See `crate::hygiene`.
    /// `==` / `!=` between two objects of a type compared by value (`String`, boxed numbers, `BigDecimal`, `java.time`).
    ObjectReferenceEquality,
    /// `BigDecimal.equals`, which compares the scale too.
    BigDecimalEquals,
    /// The result of a call that only returns something, thrown away (`s.trim();`, `total.add(x);`, `opt.map(…);`).
    IgnoredResult,
    /// `equals(Object)` without `hashCode()` in a class, or the other way round.
    EqualsWithoutHashCode,
    /// A stream, reader or connection opened into a local and never closed.
    UnclosedResource,
    /// An exception caught and dropped: an empty `catch`, or only `printStackTrace()`.
    SwallowedException,
    /// A collection changed while a for-each walks it.
    ConcurrentModification,
    /// A format string (`String.format`, a logger's `{}`) and its arguments that disagree.
    FormatArguments,
    /// `synchronized` on something that is not a lock: a literal, a boxed value, a non-`final` field, a new object.
    SuspiciousLock,
    /// A private member or a local that nothing reads.
    UnusedMember,

    // ── inheritance & overrides ──────────────────────────────────────────────────
    /// An illegal `extends`/`implements` — extending a `final`/record/enum/interface, or
    /// implementing a non-interface.
    IllegalInheritance,
    /// A concrete class that leaves an inherited abstract method unimplemented.
    MissingAbstractMethod,
    /// A type that transitively extends / implements itself.
    CyclicInheritance,
    /// An `@Override` method that overrides nothing in its (fully-known) supertype hierarchy.
    OverrideOverridesNothing,
    /// A method that overrides a `final` supertype method.
    FinalMethodOverride,
    /// An override that makes the method less visible than the one it overrides.
    WeakerAccessOverride,
    /// An override whose return type isn't covariant with the overridden method's.
    CovariantReturn,
    /// An override that declares a checked exception the overridden method doesn't.
    CheckedExceptionWidening,
    /// A subclass constructor that must chain `super(...)` because the superclass has no no-arg ctor.
    SuperConstructorRequired,

    // ── lambdas / functional ─────────────────────────────────────────────────────
    /// A lambda whose parameter count doesn't match its target functional interface's SAM.
    LambdaArity,

    // ── access ───────────────────────────────────────────────────────────────────
    /// A `private` / package-private member reached from where it isn't visible.
    InaccessibleMember,
    /// A non-static member referenced from a `static` context.
    StaticContextAccess,
    /// A field initializer that reads, by simple name, a field declared further down the class.
    ForwardReference,
    /// A `static` method called through an instance rather than through its type. *Warning.*
    StaticViaInstance,

    // ── imports ──────────────────────────────────────────────────────────────────
    /// A single-type `import a.b.C;` the resolver can't resolve.
    UnresolvedImport,
    /// A wildcard import that's already implicitly in scope (`java.lang.*` / own package). *Warning.*
    RedundantImport,
    /// An `import` line repeating one declared above it. *Warning.*
    DuplicateImport,
    /// A single-type import whose name is never used in the file. *Warning.*
    UnusedImport,

    // ── instanceof / new ─────────────────────────────────────────────────────────
    /// An `instanceof` between inconvertible concrete types.
    IncompatibleInstanceof,
    /// A `new` on an abstract class or interface.
    InstantiateAbstract,
    /// A capturing local class instantiated from a `static` member of itself.
    LocalClassFromStatic,

    // ── try / catch ──────────────────────────────────────────────────────────────
    /// A `catch` whose type is already handled by an earlier clause (unreachable).
    UnreachableCatch,
    /// A `catch` for a checked exception the `try` body cannot throw.
    UnthrownCatch,
    /// A multi-`catch` listing a type together with its supertype.
    RedundantMultiCatch,
    /// A try-with-resources whose resource type definitely isn't `AutoCloseable`.
    NonAutoCloseableResource,

    // ── pure-AST: declarations & modifiers ────────────────────────────────────────
    /// An illegal modifier combination or declaration placement (abstract body, default outside an
    /// interface, record instance field, enum-constant/ctor mismatch, `final`+`volatile`, …).
    IllegalDeclaration,
    /// An annotation applied to a target it isn't `@Target`-ed for.
    AnnotationNotApplicable,
    /// A concrete method with no body (nor `abstract`), or a private interface method without one.
    MissingMethodBody,
    /// A `public` type whose name doesn't match its file name.
    TypeNameMismatchFile,
    /// A `package` declaration that doesn't match the file's on-disk location.
    PackageMismatch,
    /// A `package-info.java` / `module-info.java` containing something it may not.
    SpecialFileContent,
    /// A language feature used below the project's target Java version.
    FeatureRequiresNewerJava,

    // ── pure-AST: duplicates & redeclaration ─────────────────────────────────────
    /// Two methods/constructors with the same erased signature in one type.
    DuplicateMethod,
    /// Two methods whose signatures collide only after generic erasure.
    ErasureClash,
    /// A duplicated local/parameter/type/field declaration in one scope.
    DuplicateDeclaration,
    /// The same interface listed twice in an `implements`/`extends` clause.
    DuplicateInterface,
    /// Two `import`s binding the same simple name to different types.
    ImportCollision,
    /// A simple name two on-demand imports both supply, with nothing closer to decide between them
    /// (javac's `ref.ambiguous`).
    AmbiguousReference,

    // ── pure-AST: constructors & records ─────────────────────────────────────────
    /// A constructor that delegates to itself (directly or via a cycle).
    RecursiveConstructor,
    /// Instance state read in the arguments of a `this(…)` / `super(…)`, before the object exists.
    ReferenceBeforeConstructor,
    /// A record component left unassigned by its canonical constructor.
    RecordConstructor,
    /// A concrete method named exactly like its class (a likely missing-`void` typo). *Warning.*
    MethodNamedLikeConstructor,

    // ── pure-AST: finals & definite assignment ───────────────────────────────────
    /// An assignment to a `final` variable or field.
    FinalAssignment,
    /// A blank `final` never assigned, or a definite-assignment violation.
    DefiniteAssignment,
    /// A local captured by a lambda/inner class and then reassigned (not effectively final).
    CapturedVariableNotFinal,

    // ── pure-AST: functional & generics ──────────────────────────────────────────
    /// A `@FunctionalInterface` that doesn't declare exactly one abstract method.
    NotAFunctionalInterface,
    /// An illegal use of generics (generic array creation, `new T()`, generic `instanceof`/`catch`).
    IllegalGenericUsage,

    // ── pure-AST: control flow ───────────────────────────────────────────────────
    /// A statement that can never be reached.
    UnreachableStatement,
    /// A statement position holding an expression that isn't a statement.
    NotAStatement,
    /// A non-`void` method / branch that can fall off the end without returning.
    MissingReturn,
    /// A `return value;` in a `void` method or constructor.
    ReturnValueFromVoid,
    /// A `case` falling through into the next with code in between. *Warning.*
    SwitchFallthrough,
    /// A `finally` block that completes abruptly (swallows the try's outcome). *Warning.*
    FinallyAbrupt,

    // ── pure-AST: switch ─────────────────────────────────────────────────────────
    /// A `switch` on a selector type the language doesn't permit.
    IllegalSwitchSelector,
    /// A `switch` expression whose arms don't all yield a value.
    SwitchExpressionIncomplete,
    /// Two `case` labels with the same constant.
    DuplicateCaseLabel,

    // ── pure-AST: expressions (lints) ────────────────────────────────────────────
    /// `x = x` — a self-assignment with no effect. *Warning.*
    SelfAssignment,
    /// `receiver.equals(arg)` where the receiver type and arg type are provably disjoint, so the call
    /// can never return `true` (e.g. `Boolean.TRUE.equals(someString)`). *Warning.*
    ImpossibleEquals,
    /// A constant division (or modulo) by zero. *Warning.*
    DivisionByZero,
    /// A stray `;` empty statement. *Warning.*
    EmptyStatement,
    /// A `String` compared with `==`/`!=` (reference identity, not contents). *Warning.*
    StringReferenceEquality,
    /// A local-variable `var` whose initializer gives no inferable type.
    VarTypeInferenceFailed,

    // ── branches & labels ────────────────────────────────────────────────────────
    /// A `break` outside any loop or `switch`, or a `continue` outside any loop.
    BranchOutsideLoop,
    /// A `break`/`continue` naming a label that no enclosing statement declares.
    UnknownLabel,

    /// An `if` whose body is a bare `;` — the guarded statement is outside the `if`, not in it.
    EmptyIfBody,

    // ── initializers ─────────────────────────────────────────────────────────────
    /// A field initializer that reads the field it is initializing.
    SelfReferencingInitializer,

    // ── annotations ──────────────────────────────────────────────────────────────
    /// The same annotation element given a value twice (`@Foo(a = 1, a = 2)`).
    DuplicateAnnotationValue,
    /// A value given for an element the annotation type does not declare (`@Column(nulable = true)`).
    UnknownAnnotationElement,
    /// An annotation used without giving a value for an element that has no `default` (`@Column`
    /// where `name()` is required).
    MissingAnnotationElement,
    /// An `@interface` element declared with a type an annotation element cannot have
    /// (`MyObj[] o();`).
    InvalidAnnotationElementType,
    /// The same annotation written twice on one declaration, without being `@Repeatable`.
    NotRepeatableAnnotation,
    /// An annotation element given a value that is not a constant expression.
    NonConstantAnnotationValue,
    /// An annotation element given a value whose type cannot be the declared one.
    AnnotationValueType,

    // ── pure-AST: syntax ─────────────────────────────────────────────────────────
    /// A tree-sitter `ERROR` node — a genuine syntax error.
    SyntaxError,
    /// A tree-sitter `MISSING` node — a token the grammar expected but didn't find.
    MissingToken,
}

impl CheckId {
    /// The stable machine slug for this kind — rides on [`Diagnostic::code`].
    pub const fn code(self) -> &'static str {
        use CheckId::*;
        match self {
            UnknownMember => "unknown-member",
            UnknownField => "unknown-field",
            WrongArgumentCount => "wrong-argument-count",
            ArgumentType => "argument-type",
            UnresolvedSuperMethod => "unresolved-super-method",
            UnresolvedCall => "unresolved-call",
            UnresolvedType => "unresolved-type",
            UnresolvedSymbol => "unresolved-symbol",
            WrongTypeArgumentCount => "wrong-type-argument-count",
            RawOptional => "raw-optional",
            FlatMapReturn => "flat-map-return",
            IncompatibleType => "incompatible-type",
            LossyConversion => "lossy-conversion",
            NonBooleanCondition => "non-boolean-condition",
            BadOperand => "bad-operand",
            UnhandledCheckedException => "unhandled-checked-exception",
            NonExhaustiveEnumSwitch => "non-exhaustive-enum-switch",
            IncompatibleCaseLabel => "incompatible-case-label",
            UnknownEnumCaseLabel => "unknown-enum-case-label",
            NullDereference => "null-dereference",
            ConstantCondition => "constant-condition",
            DeadStore => "dead-store",
            InfiniteLoop => "infinite-loop",
            DeadBranch => "dead-branch",
            PossibleNullDereference => "possible-null-dereference",
            ObjectReferenceEquality => "object-reference-equality",
            BigDecimalEquals => "bigdecimal-equals",
            IgnoredResult => "ignored-result",
            EqualsWithoutHashCode => "equals-without-hashcode",
            UnclosedResource => "unclosed-resource",
            SwallowedException => "swallowed-exception",
            ConcurrentModification => "concurrent-modification",
            FormatArguments => "format-arguments",
            SuspiciousLock => "suspicious-lock",
            UnusedMember => "unused-member",
            IllegalInheritance => "illegal-inheritance",
            MissingAbstractMethod => "missing-abstract-method",
            CyclicInheritance => "cyclic-inheritance",
            OverrideOverridesNothing => "override-overrides-nothing",
            FinalMethodOverride => "final-method-override",
            WeakerAccessOverride => "weaker-access-override",
            CovariantReturn => "covariant-return",
            CheckedExceptionWidening => "checked-exception-widening",
            SuperConstructorRequired => "super-constructor-required",
            LambdaArity => "lambda-arity",
            InaccessibleMember => "inaccessible-member",
            StaticContextAccess => "static-context-access",
            ForwardReference => "illegal-forward-reference",
            StaticViaInstance => "static-via-instance",
            UnresolvedImport => "unresolved-import",
            RedundantImport => "redundant-import",
            DuplicateImport => "duplicate-import",
            UnusedImport => "unused-import",
            IncompatibleInstanceof => "incompatible-instanceof",
            InstantiateAbstract => "instantiate-abstract",
            LocalClassFromStatic => "local-class-from-static",
            UnreachableCatch => "unreachable-catch",
            UnthrownCatch => "unthrown-catch",
            RedundantMultiCatch => "redundant-multi-catch",
            NonAutoCloseableResource => "non-autocloseable-resource",
            IllegalDeclaration => "illegal-declaration",
            AnnotationNotApplicable => "annotation-not-applicable",
            MissingMethodBody => "missing-method-body",
            TypeNameMismatchFile => "type-name-mismatch-file",
            PackageMismatch => "package-mismatch",
            SpecialFileContent => "special-file-content",
            FeatureRequiresNewerJava => "feature-requires-newer-java",
            DuplicateMethod => "duplicate-method",
            ErasureClash => "erasure-clash",
            DuplicateDeclaration => "duplicate-declaration",
            DuplicateInterface => "duplicate-interface",
            ImportCollision => "import-collision",
            AmbiguousReference => "ambiguous-reference",
            RecursiveConstructor => "recursive-constructor",
            ReferenceBeforeConstructor => "reference-before-constructor",
            RecordConstructor => "record-constructor",
            MethodNamedLikeConstructor => "method-named-like-constructor",
            FinalAssignment => "final-assignment",
            DefiniteAssignment => "definite-assignment",
            CapturedVariableNotFinal => "captured-variable-not-final",
            NotAFunctionalInterface => "not-a-functional-interface",
            IllegalGenericUsage => "illegal-generic-usage",
            UnreachableStatement => "unreachable-statement",
            NotAStatement => "not-a-statement",
            MissingReturn => "missing-return",
            ReturnValueFromVoid => "return-value-from-void",
            SwitchFallthrough => "switch-fallthrough",
            FinallyAbrupt => "finally-abrupt-completion",
            IllegalSwitchSelector => "illegal-switch-selector",
            SwitchExpressionIncomplete => "switch-expression-incomplete",
            DuplicateCaseLabel => "duplicate-case-label",
            SelfAssignment => "self-assignment",
            ImpossibleEquals => "impossible-equals",
            DivisionByZero => "division-by-zero",
            EmptyStatement => "empty-statement",
            StringReferenceEquality => "string-reference-equality",
            VarTypeInferenceFailed => "var-type-inference-failed",
            BranchOutsideLoop => "branch-outside-loop",
            UnknownLabel => "unknown-label",
            EmptyIfBody => "empty-if-body",
            SelfReferencingInitializer => "self-referencing-initializer",
            DuplicateAnnotationValue => "duplicate-annotation-value",
            UnknownAnnotationElement => "unknown-annotation-element",
            MissingAnnotationElement => "missing-annotation-element",
            InvalidAnnotationElementType => "invalid-annotation-element-type",
            NotRepeatableAnnotation => "not-repeatable-annotation",
            NonConstantAnnotationValue => "non-constant-annotation-value",
            AnnotationValueType => "annotation-value-type",
            SyntaxError => "syntax-error",
            MissingToken => "missing-token",
        }
    }

    /// The default severity string (`"error"` / `"warning"`) for this kind.
    pub const fn severity(self) -> &'static str {
        use CheckId::*;
        match self {
            // Style / hygiene lints — not compile errors.
            RedundantImport | DuplicateImport | UnusedImport | MethodNamedLikeConstructor
            | SwitchFallthrough | FinallyAbrupt | SelfAssignment | DivisionByZero | EmptyStatement
            | StringReferenceEquality | ImpossibleEquals | ConstantCondition | DeadStore
            | InfiniteLoop | DeadBranch | PossibleNullDereference
            | ObjectReferenceEquality | BigDecimalEquals | IgnoredResult | EqualsWithoutHashCode | UnclosedResource
            | SwallowedException | ConcurrentModification | FormatArguments | SuspiciousLock
            | UnusedMember | EmptyIfBody | StaticViaInstance | RawOptional => "warning",
            // Everything else is a compile-level error.
            _ => "error",
        }
    }

    /// Build a [`Diagnostic`] of this kind spanning `[start, end)`.
    pub fn span(self, start: usize, end: usize, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            message: message.into(),
            severity: self.severity().to_string(),
            code: self.code().to_string(),
            start,
            end,
        }
    }

    /// Build a [`Diagnostic`] of this kind spanning `node`.
    pub fn at(self, node: Node, message: impl Into<String>) -> Diagnostic {
        self.span(node.start_byte(), node.end_byte(), message)
    }

    /// Every check kind, for a settings screen that lists them.
    ///
    /// Hand-maintained beside the `code()` match rather than derived: there is no reflection over a
    /// Rust enum, and a catalog that silently missed a kind would be a check nobody could ever
    /// configure.
    ///
    /// A new variant added to `code()` and not to this is the one mistake to watch for, and it is
    /// worth being precise about what does and does not catch it. `code()` is an exhaustive match,
    /// so the compiler forces a new variant to be handled THERE. Nothing forces it into this list —
    /// no test can, short of deriving both from one macro. `catalog_codes_are_unique_and_kebab_case`
    /// guards what is guardable (a code duplicated between two kinds, a mis-spelled slug); the rest
    /// is the reviewer's job, so add the variant here in the same edit as `code()`.
    pub const ALL: &'static [CheckId] = {
        use CheckId::*;
        &[
            UnknownMember,
            UnknownField,
            WrongArgumentCount,
            ArgumentType,
            UnresolvedSuperMethod,
            UnresolvedCall,
            UnresolvedType,
            UnresolvedSymbol,
            WrongTypeArgumentCount,
            RawOptional,
            FlatMapReturn,
            IncompatibleType,
            LossyConversion,
            NonBooleanCondition,
            BadOperand,
            UnhandledCheckedException,
            NonExhaustiveEnumSwitch,
            IncompatibleCaseLabel,
            UnknownEnumCaseLabel,
            NullDereference,
            ConstantCondition,
            DeadStore,
            InfiniteLoop,
            DeadBranch,
            PossibleNullDereference,
            ObjectReferenceEquality,
            BigDecimalEquals,
            IgnoredResult,
            EqualsWithoutHashCode,
            UnclosedResource,
            SwallowedException,
            ConcurrentModification,
            FormatArguments,
            SuspiciousLock,
            UnusedMember,
            IllegalInheritance,
            MissingAbstractMethod,
            CyclicInheritance,
            OverrideOverridesNothing,
            FinalMethodOverride,
            WeakerAccessOverride,
            CovariantReturn,
            CheckedExceptionWidening,
            SuperConstructorRequired,
            LambdaArity,
            InaccessibleMember,
            StaticContextAccess,
            ForwardReference,
            StaticViaInstance,
            UnresolvedImport,
            RedundantImport,
            DuplicateImport,
            UnusedImport,
            IncompatibleInstanceof,
            InstantiateAbstract,
            LocalClassFromStatic,
            UnreachableCatch,
            UnthrownCatch,
            RedundantMultiCatch,
            NonAutoCloseableResource,
            IllegalDeclaration,
            AnnotationNotApplicable,
            MissingMethodBody,
            TypeNameMismatchFile,
            PackageMismatch,
            SpecialFileContent,
            FeatureRequiresNewerJava,
            DuplicateMethod,
            ErasureClash,
            DuplicateDeclaration,
            DuplicateInterface,
            ImportCollision,
            AmbiguousReference,
            RecursiveConstructor,
            ReferenceBeforeConstructor,
            RecordConstructor,
            MethodNamedLikeConstructor,
            FinalAssignment,
            DefiniteAssignment,
            CapturedVariableNotFinal,
            NotAFunctionalInterface,
            IllegalGenericUsage,
            UnreachableStatement,
            NotAStatement,
            MissingReturn,
            ReturnValueFromVoid,
            SwitchFallthrough,
            FinallyAbrupt,
            IllegalSwitchSelector,
            SwitchExpressionIncomplete,
            DuplicateCaseLabel,
            SelfAssignment,
            ImpossibleEquals,
            DivisionByZero,
            EmptyStatement,
            StringReferenceEquality,
            VarTypeInferenceFailed,
            BranchOutsideLoop,
            UnknownLabel,
            EmptyIfBody,
            SelfReferencingInitializer,
            DuplicateAnnotationValue,
            UnknownAnnotationElement,
            MissingAnnotationElement,
            InvalidAnnotationElementType,
            NotRepeatableAnnotation,
            NonConstantAnnotationValue,
            AnnotationValueType,
            SyntaxError,
            MissingToken,
        ]
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two kinds sharing a `code` would make them one kind to every consumer that keys off it — the
    /// inspection policy, a suppression comment, a settings row — and the collision is invisible at
    /// the call site. A slug that isn't kebab-case is the other half: `code()` is written into config
    /// files and `// bennu:ignore` comments, so its spelling is a contract.
    #[test]
    fn catalog_codes_are_unique_and_kebab_case() {
        let mut seen = std::collections::HashSet::new();
        for id in CheckId::ALL {
            let code = id.code();
            assert!(!code.is_empty(), "{id:?} has an empty code");
            assert!(
                code.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
                "{id:?} code is not kebab-case: {code}"
            );
            assert!(seen.insert(code), "two kinds share the code {code}");
        }
    }

    /// Severity is consumed as a wire string; a typo would silently render as an unknown level.
    #[test]
    fn every_severity_is_a_known_level() {
        for id in CheckId::ALL {
            assert!(
                matches!(id.severity(), "error" | "warning"),
                "{id:?} has an unknown severity: {}",
                id.severity()
            );
        }
    }
}
