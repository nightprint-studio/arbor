package corpus.attribution;

import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;
import java.util.function.Function;
import java.util.function.Supplier;

/** One attribution error per declaration, across the shapes a typo produces: operators, indexes, conversions, scopes, instantiation. */
public class AttributionMixBad {
    interface Shape { double area(); }
    static abstract class Base { abstract void f(); }
    static final class Fin { }
    static class Sub extends Fin { } // error: compiler.err.cant.inherit.from.final
    static class ImplClass implements Base { } // error: compiler.err.intf.expected.here
    static class ExtIface extends Shape { } // error: compiler.err.no.intf.expected.here
    enum Color { RED, GREEN }
    record Pt(int x, int y) { int z; } // error: compiler.err.record.cannot.declare.instance.fields
    sealed interface S permits S1 { }
    record S1() implements S { }
    record S2() implements S { } // error: compiler.err.cant.inherit.from.sealed
    static class P { P(int x) { } }
    static class Q extends P { } // error: compiler.err.cant.apply.symbol
    static class R extends P { R() { System.out.println(); } } // error: compiler.err.cant.apply.symbol
    static class T1 { T1() { int a = 1; this(2); } T1(int x) { } } // error: compiler.err.call.must.be.first.stmt.in.ctor

    int inst;
    void instMethod() { }

    static void staticCtx() { instMethod(); } // error: compiler.err.non-static.cant.be.ref
    static void staticField() { int a = inst; } // error: compiler.err.non-static.cant.be.ref
    static void thisInStatic() { Object o = this; } // error: compiler.err.non-static.cant.be.ref
    void newAbstract() { Base b = new Base(); } // error: compiler.err.abstract.cant.be.instantiated
    void newInterface() { Shape s = new Shape(); } // error: compiler.err.abstract.cant.be.instantiated
    void newEnum() { Color c = new Color(); } // error: compiler.err.enum.cant.be.instantiated
    void assignFinal() { final int x = 1; x = 2; } // error: compiler.err.cant.assign.val.to.var
    void fieldOnString() { int n = "s".length; } // error: compiler.err.cant.resolve.location
    void lengthCall() { int[] a = {1}; int n = a.length(); } // error: compiler.err.cant.resolve.location.args
    void derefPrimitive() { int i = 1; String s = i.toString(); } // error: compiler.err.cant.deref
    void charFromString() { char c = "a"; } // error: compiler.err.prob.found.req
    void boolFromInt() { boolean b = 1; } // error: compiler.err.prob.found.req
    void ifInt() { if (1) { } } // error: compiler.err.prob.found.req
    void whileString() { while ("x") { } } // error: compiler.err.prob.found.req
    void voidReturnsValue() { return 1; } // error: compiler.err.prob.found.req
    int missingValue() { return; } // error: compiler.err.prob.found.req
    void breakOutside() { break; } // error: compiler.err.break.outside.switch.loop
    void continueOutside() { continue; } // error: compiler.err.cont.outside.loop
    void foreachNonIterable() { for (String s : 5) { } } // error: compiler.err.foreach.not.applicable.to.type
    void tryNotCloseable() { try (String s = "x") { } } // error: compiler.err.prob.found.req
    void neverThrown() { try { int a = 1; } catch (IOException e) { } } // error: compiler.err.except.never.thrown.in.try
    void instanceofBad() { Integer i = 1; boolean b = i instanceof String; } // error: compiler.err.prob.found.req
    void varNoInit() { var x; } // error: compiler.err.cant.infer.local.var.type
    void varNull() { var x = null; } // error: compiler.err.cant.infer.local.var.type
    void varLambda() { var f = () -> 1; } // error: compiler.err.cant.infer.local.var.type
    void primitiveGeneric() { List<int> l = null; } // error: compiler.err.type.found.req
    void lambdaBad() { Runnable r = () -> 5; } // error: compiler.err.prob.found.req
    void lambdaWrongReturn() { Function<String, Integer> f = s -> s; } // error: compiler.err.prob.found.req
    void lambdaArity() { Function<String, Integer> f = (a, b) -> 1; } // error: compiler.err.prob.found.req
    void supplierVoid() { Supplier<String> s = () -> { }; } // error: compiler.err.prob.found.req
    void ofMismatch() { Optional<String> o = Optional.of(1); } // error: compiler.err.prob.found.req
    void listAddWrong() { List<String> l = new ArrayList<>(); l.add(1); } // error: compiler.err.cant.apply.symbols
    void arrayInit() { int[] a = new int[]{"x"}; } // error: compiler.err.prob.found.req
    void arrayIndexString() { int[] a = {1}; int b = a["x"]; } // error: compiler.err.prob.found.req
    void dupCase(int k) { switch (k) { case 1: break; case 1: break; } } // error: compiler.err.duplicate.case.label
    void unknownMethodRef() { Runnable r = AttributionMixBad::nope; } // error: compiler.err.invalid.mref
    void callWrongArgs() { instMethod(1); } // error: compiler.err.cant.apply.symbol
    void stringMethodWrong() { "s".substring("a"); } // error: compiler.err.cant.apply.symbols
    void compareIncomparable() { boolean b = "s" == 1; } // error: compiler.err.operator.cant.be.applied.1
    void notOnString() { boolean b = !"s"; } // error: compiler.err.operator.cant.be.applied
    void negString() { int a = -"s"; } // error: compiler.err.operator.cant.be.applied
    void incString() { String s = "a"; s++; } // error: compiler.err.operator.cant.be.applied
    void minusStrings() { String a = "a" - "b"; } // error: compiler.err.operator.cant.be.applied.1
    void andInts() { boolean b = 1 && 2; } // error: compiler.err.operator.cant.be.applied.1
    void ternaryCond() { int a = "s" ? 1 : 2; } // error: compiler.err.prob.found.req
    void castBad() { String s = (String) 1; } // error: compiler.err.prob.found.req
    void newInnerWrongArgs() { P p = new P(); } // error: compiler.err.cant.apply.symbol
    void superCallMissing() { Object o = new Object(1); } // error: compiler.err.cant.apply.symbol
    void genericBound() { AttributionMixBad.<String>bounded("x"); } // error: compiler.err.cant.apply.symbol.noargs
    static <T extends Number> void bounded(T t) { }
    void dupVar() { int a = 1; int a = 2; } // error: compiler.err.already.defined
    void dupParam(int a, int a) { } // error: compiler.err.already.defined
    void shadowParam(int a) { int a = 1; } // error: compiler.err.already.defined
    void lambdaShadow() { int a = 1; Runnable r = () -> { int a = 2; }; } // error: compiler.err.already.defined
    void unknownType() { Missing m = null; } // error: compiler.err.cant.resolve.location
    void unknownGenericArg() { List<Missing> l = null; } // error: compiler.err.cant.resolve.location
    void throwsNonThrowable() { throw "x"; } // error: compiler.err.prob.found.req
    void assertInt() { assert 1; } // error: compiler.err.prob.found.req
    void synchronizedPrim() { synchronized (1) { } } // error: compiler.err.type.found.req
    void switchOnLong(long l) { switch (l) { default: } } // error: compiler.err.selector.type.not.allowed
    void switchOnBoolean(boolean b) { switch (b) { default: } } // error: compiler.err.selector.type.not.allowed
    void returnInInit() { Runnable r = () -> { return 1; }; } // error: compiler.err.prob.found.req
    void compoundBad() { boolean b = true; b += 1; } // error: compiler.err.operator.cant.be.applied.1
    void arrayToList() { List<String> l = new String[0]; } // error: compiler.err.prob.found.req
    void intToString() { String s = 1; } // error: compiler.err.prob.found.req
    void stringToObjectArray() { Object[] o = "x"; } // error: compiler.err.prob.found.req
    void methodOnVoid() { instMethod().toString(); } // error: compiler.err.cant.deref
    void voidAsValue() { int a = instMethod(); } // error: compiler.err.prob.found.req
    void nullMethod() { null.toString(); } // error: compiler.err.cant.deref
    void ctorOfGenericRaw() { List<String> l = new List<String>(); } // error: compiler.err.abstract.cant.be.instantiated
}
