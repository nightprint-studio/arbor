//! A shape filled with the command's words: a library's constant, a variable the project passes, a builder's setters or the
//! plain slots through the binder, the page in scope.

use std::collections::{BTreeMap, HashSet};

use super::fit::returned_element;
use crate::decl::{subject_of, Decls};
use crate::expr::{bind_builder, bind_slots, silent, Binding, Ctx, Mode, Part, TEXT_ONLY};
use crate::habits::Habits;
use crate::outcome::{reason, slot, Ask, Opt};
use crate::templates::synth::{BUILDER, PAGE};
use crate::templates::{Shape, VAR};
use crate::words::{self, names, subwords};

/// The command's words on a shape's slots. A library constant takes the word that names one of the values the project
/// passes it; a builder takes the words on its setters; the page is the one in scope (a parameter, in a new method); the other
/// slots go through the binder, the shape's subject and method words skipped unless they name a slot. A constant comes back
/// qualified as the project writes it (`Snake.Direction.SOUTH`). `Err` unless every slot is filled.
#[allow(clippy::too_many_arguments)]
pub(super) fn fill_shape(shape: &Shape, decls: &Decls, ctx: &Ctx, habits: &dyn Habits, mode: Mode, tokens: &[String], in_test: bool) -> Result<Binding, Part> {
    let mut words: Vec<String> = tokens.to_vec();
    let mut library: Vec<(usize, String)> = Vec::new();
    library_constants(shape, in_test, &mut words, &mut library)?;
    passed_variables(shape, ctx, &mut words, &mut library)?;
    let builder = shape.slots.iter().position(|s| s.1.starts_with(BUILDER));
    let pages: Vec<usize> = (0..shape.slots.len()).filter(|i| shape.slots[*i].1 == PAGE).collect();
    let others: Vec<usize> = (0..shape.slots.len()).filter(|i| !shape.slots[*i].1.starts_with('§') && shape.slots[*i].1 != VAR && Some(*i) != builder && !pages.contains(i)).collect();
    let skipped = skipped_words(shape, decls, &others, builder);
    let mut b = match builder {
        Some(k) => fill_builder(shape, decls, ctx, habits, mode, k, &others, &words, &skipped)?,
        None => fill_plain(shape, decls, ctx, habits, mode, &others, &words, &skipped)?,
    };
    fill_pages(&mut b, decls, ctx, mode, pages)?;
    for (i, v) in library {
        b.set.insert(i, v);
    }
    Ok(b)
}

/// A library constant's slot: the word that names one of the values the code passes it (in a test, the tests' too).
fn library_constants(shape: &Shape, in_test: bool, words: &mut Vec<String>, library: &mut Vec<(usize, String)>) -> Result<(), Part> {
    for (i, (_, ty)) in shape.slots.iter().enumerate() {
        let Some(owner) = ty.strip_prefix('§') else { continue };
        let plain = |k: &str| k.to_lowercase().replace('_', "");
        // the values the code passes it; in a test, the tests' too
        let values: Vec<&String> = shape.seen[i].iter().chain(shape.seen_tests[i].iter().filter(|_| in_test)).collect();
        let hit = values.iter().find_map(|k| {
            let p = plain(k);
            (0..words.len()).find_map(|j| {
                if words[j] == p {
                    Some((j, 1, k))
                } else if j + 1 < words.len() && format!("{}{}", words[j], words[j + 1]) == p {
                    Some((j, 2, k))
                } else {
                    None
                }
            })
        });
        let Some((j, n, k)) = hit else { return Err(silent(format!("nessuna costante di {owner} che il progetto passa qui è detta nel comando"))) };
        library.push((i, format!("{owner}.{k}")));
        words.drain(j..j + n);
        // and the words that named this slot (`key etag`): they were for it
        let name = subwords(&shape.slots[i].0);
        words.retain(|w| !name.iter().any(|p| names(w, p)));
    }
    Ok(())
}

/// A variable the project passes (`.id(orderId)`): the variable at hand the words name, else one called like the field.
fn passed_variables(shape: &Shape, ctx: &Ctx, words: &mut Vec<String>, library: &mut Vec<(usize, String)>) -> Result<(), Part> {
    for (i, (slot_name, ty)) in shape.slots.iter().enumerate() {
        if ty != VAR {
            continue;
        }
        let field = slot_name.rsplit('.').next().unwrap_or(slot_name);
        let at_hand: Vec<&String> = ctx.vars.iter().chain(&ctx.fields).map(|(_, n)| n).collect();
        let by_word = words.iter().position(|w| at_hand.iter().any(|n| n.to_lowercase() == *w));
        let chosen = match by_word {
            Some(j) => {
                let w = words.remove(j);
                at_hand.into_iter().find(|n| n.to_lowercase() == w).cloned()
            }
            None => at_hand.into_iter().find(|n| n.eq_ignore_ascii_case(field) || n.to_lowercase().starts_with(&field.to_lowercase()) || n.to_lowercase().ends_with(&field.to_lowercase())).cloned(),
        };
        let Some(v) = chosen else { return Err(silent(format!("«{slot_name}» vuole una variabile: nominala (qui non ce n’è una che si chiami come il campo)"))) };
        library.push((i, v));
        // and the words that named this slot (`dove id`): they were for it
        let name = subwords(slot_name);
        words.retain(|w| !name.iter().any(|p| names(w, p)));
    }
    Ok(())
}

/// The words the binder skips: the service's subject, the thing that comes back, and the method's words — unless they name
/// a slot.
fn skipped_words(shape: &Shape, decls: &Decls, others: &[usize], builder: Option<usize>) -> HashSet<String> {
    let slot_words: HashSet<String> = others.iter().flat_map(|i| subwords(&shape.slots[*i].0)).collect();
    // the words of the method's name and the ones the project says it with: they say which call, not which value
    let method_words = subwords(&shape.method).into_iter().chain(decls.aliases_of(&shape.receiver_type, &shape.method).iter().cloned()).chain(shape.aliases.iter().cloned());
    // a word of the method that also starts a slot's name (`user` of `…_for_user` and `username`) may name that slot
    let slot_names: Vec<String> = others
        .iter()
        .map(|i| shape.slots[*i].0.to_lowercase())
        .chain(builder.into_iter().flat_map(|k| decls.builder_setters(&shape.slots[k].1[BUILDER.len()..]).unwrap_or_default().into_iter().map(|(n, _)| n.to_lowercase())))
        .collect();
    let starts_a_slot = |w: &str| w.chars().count() >= 4 && slot_names.iter().any(|n| n.starts_with(w));
    // and the thing that comes back (`comunicazione` for an `Optional<Comunicazione>`): it says what is asked for, it is no
    // value of a filter — a label of a constant saying it too would otherwise put a filter nobody asked for
    let returned: Vec<String> = returned_element(&shape.ret).filter(|e| decls.class(e).is_some_and(|c| !c.is_enum())).map(subject_of).unwrap_or_default();
    subject_of(&shape.receiver_type).into_iter().chain(returned).chain(method_words.filter(|w| !slot_words.contains(w) && !starts_a_slot(w))).collect()
}

/// The builder slot `k`: the words on its setters, or an object of its type at hand.
#[allow(clippy::too_many_arguments)]
fn fill_builder(shape: &Shape, decls: &Decls, ctx: &Ctx, habits: &dyn Habits, mode: Mode, k: usize, others: &[usize], words: &[String], skipped: &HashSet<String>) -> Result<Binding, Part> {
    if !others.is_empty() {
        return Err(silent(format!("{}.{} vuole anche altri argomenti oltre al filtro", shape.receiver_type, shape.method)));
    }
    let ty = &shape.slots[k].1[BUILDER.len()..];
    // an object of that type at hand — the one the words name, else the only one — before a builder the command
    // gives nothing to (`download doc` with a `DocRequest doc` in scope is `download(doc)`)
    let at_hand: Vec<&(String, String)> = ctx.vars.iter().chain(&ctx.fields).filter(|(t, _)| t == ty).collect();
    let named = at_hand.iter().find(|(_, n)| words.iter().any(|w| names(w, n) || subwords(n).iter().any(|p| p.chars().count() > 2 && names(w, p))));
    let pick = named.or(if at_hand.len() == 1 { at_hand.first() } else { None }).map(|(_, n)| n.clone());
    Ok(match (bind_builder(decls, ctx, habits, mode, ty, words, skipped), pick) {
        (Ok((arg, mut b)), _) if b.used > 0 => {
            b.set = BTreeMap::from([(k, arg)]);
            b
        }
        (_, Some(v)) => Binding {
            set: BTreeMap::from([(k, v.clone())]),
            asks: Vec::new(),
            why: vec![reason(format!("{} preso da «{v}», che hai in mano: il comando non dice cosa metterci", shape.slots[k].0), 0.9)],
            told: vec![format!("{} = {v}", shape.slots[k].0)],
            values: Vec::new(),
            params: Vec::new(),
            used: 1,
            related: 0,
            unsaid: 0,
        },
        (Ok((arg, mut b)), None) => {
            b.set = BTreeMap::from([(k, arg)]);
            b
        }
        (Err(e), None) => return Err(e),
    })
}

/// The plain slots `others` through the binder; an object nobody said from what is at hand, an enum's value nobody said
/// asked; each constant qualified as the project writes its owner.
#[allow(clippy::too_many_arguments)]
fn fill_plain(shape: &Shape, decls: &Decls, ctx: &Ctx, habits: &dyn Habits, mode: Mode, others: &[usize], words: &[String], skipped: &HashSet<String>) -> Result<Binding, Part> {
    let defs: Vec<(String, String)> = others.iter().map(|i| shape.slots[*i].clone()).collect();
    // a text slot of the project's that never took a constant takes the words as text
    let hints: Vec<String> = others
        .iter()
        .map(|i| if !shape.synthetic && shape.slots[*i].1 == "String" && shape.seen[*i].is_empty() { TEXT_ONLY.to_string() } else { shape.qualifiers[*i].clone() })
        .collect();
    let mut b = bind_slots(decls, ctx, habits, mode, &defs, &hints, words, skipped)?;
    objects_at_hand(&mut b, decls, ctx, &defs);
    ask_unsaid_enums(&mut b, shape, decls, habits, &defs, others);
    if b.set.len() != defs.len() {
        return Err(silent(format!("{}.{} vuole {} argomenti", shape.receiver_type, shape.method, shape.arity)));
    }
    let mut set = BTreeMap::new();
    for (local, value) in std::mem::take(&mut b.set) {
        let i = others[local];
        // the project's qualification of the owner (`Snake.Direction` where the binder says `Direction`)
        let q = &shape.qualifiers[i];
        // and the same simple name of another package's type (`Transport` here, `Netty.Transport` found) is the project's
        let value = match value.rsplit_once('.') {
            Some((owner, k)) if !q.is_empty() && q != owner && q.rsplit('.').next() == owner.rsplit('.').next() => format!("{q}.{k}"),
            _ => value,
        };
        set.insert(i, value);
    }
    b.set = set;
    Ok(b)
}

/// An object nobody said (`isExpired(Tender)`): the one of its type at hand, a variable or a field, when there is only
/// one — or the one of its name.
fn objects_at_hand(b: &mut Binding, decls: &Decls, ctx: &Ctx, defs: &[(String, String)]) {
    for (local, (name, ty)) in defs.iter().enumerate() {
        if b.set.contains_key(&local) || is_value_type(decls, ty) {
            continue;
        }
        let at_hand: Vec<&(String, String)> = ctx.vars.iter().chain(&ctx.fields).filter(|(t, _)| t == ty).collect();
        let pick = at_hand.iter().find(|v| words::same(&v.1, name)).or(if at_hand.len() == 1 { at_hand.first() } else { None });
        if let Some(v) = pick {
            b.set.insert(local, v.1.clone());
            b.why.push(reason(format!("{name} preso da «{}», l’unico {ty} qui", v.1), 0.9));
        }
    }
}

/// A value of an enum nobody said (`count(stato, tipo)` and only the state said): the question, its constants as the
/// options — the ones the project passes there first. A declared signature only: the project's own shapes come in the
/// forms it writes, one of them may need fewer.
fn ask_unsaid_enums(b: &mut Binding, shape: &Shape, decls: &Decls, habits: &dyn Habits, defs: &[(String, String)], others: &[usize]) {
    for (local, (name, ty)) in defs.iter().enumerate().filter(|_| shape.synthetic) {
        if b.set.contains_key(&local) {
            continue;
        }
        let Some(e) = decls.class(ty).filter(|c| c.is_enum() && !c.constants.is_empty()) else { continue };
        let owner = crate::expr::written_owner(e);
        let seen = &shape.seen[others[local]];
        let mut constants: Vec<&String> = e.constants.iter().filter(|k| seen.contains(k)).collect();
        constants.extend(e.constants.iter().filter(|k| !seen.contains(k)));
        let key = format!("value:{name}@{}.{}", shape.receiver_type, shape.method);
        let preselect = habits.choice(&key).and_then(|(l, _)| constants.iter().position(|k| **k == l)).unwrap_or(0);
        b.asks.push(Ask {
            key,
            question: format!("«{name}»: quale {}?", e.name),
            options: constants.iter().map(|k| Opt { label: k.to_string(), detail: String::new(), fragment: format!("{owner}.{k}") }).collect(),
            preselect,
            remember: format!("Ricorda: qui «{name}» è {}", constants[preselect]),
        });
        b.set.insert(local, slot(b.asks.len() - 1));
        b.why.push(reason(format!("{name} non detto: lo chiedo"), 0.8));
        b.unsaid += 1;
    }
}

/// The page slots: the page in scope; in a new method a parameter; else the page type's own «everything».
fn fill_pages(b: &mut Binding, decls: &Decls, ctx: &Ctx, mode: Mode, pages: Vec<usize>) -> Result<(), Part> {
    for k in pages {
        let page = ctx.vars.iter().chain(&ctx.fields).find(|(t, _)| t == PAGE).map(|(_, n)| n.clone());
        let page = match (page, mode) {
            (Some(v), _) => v,
            (None, Mode::Method) => {
                b.params.push((PAGE.into(), "page".into()));
                "page".to_string()
            }
            // none at hand: the page type's own «everything» when it has one (`Pageable.unpaged()`), else nothing to pass
            (None, Mode::Expr) => match decls.class(PAGE).and_then(|c| c.methods.iter().find(|m| m.is_static && m.params.is_empty() && m.ret == PAGE && !m.name.starts_with('<'))) {
                Some(m) => format!("{PAGE}.{}()", m.name),
                None => return Err(silent("paginazione chiesta, e qui non c’è nessuna pagina")),
            },
        };
        b.set.insert(k, page);
    }
    Ok(())
}

/// Whether a slot's type is a value a command says (text, a number, a flag, an enum's constant, a date) rather than an
/// object at hand.
fn is_value_type(decls: &Decls, ty: &str) -> bool {
    matches!(ty, "String" | "int" | "Integer" | "long" | "Long" | "boolean" | "Boolean" | "double" | "Double" | "float" | "Float" | "short" | "Short" | "BigDecimal" | "LocalDate" | "LocalDateTime" | "Date" | "Instant")
        || ty.starts_with('§')
        || ty.starts_with(BUILDER)
        || ty == PAGE
        || decls.class(ty).is_some_and(|c| c.is_enum())
}
