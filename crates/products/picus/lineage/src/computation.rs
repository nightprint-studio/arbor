//! What to do about a computed column.
//!
//! A trace that ends on "computed from these columns" is true and, to someone who came to
//! recover the work the view does, not yet useful: the expression is not shown, the ingredients are
//! names in a view rather than places in a table, and nothing says what the kind of computation
//! means for getting the value back. This turns what the parser read and what the walk followed
//! into that answer, in four parts:
//!
//! * the **expression**, as written, and where (which view holds it);
//! * the same expression **on base tables**, each ingredient replaced by the column it was followed
//!   to — the formula a reader can lift out of the view;
//! * a **query** that computes it (the expression with the `FROM` it is written against);
//! * **steps**, by kind of computation, in terms of what can and cannot be written back.
//!
//! Pure text over what is already known: nothing here reads a database, and nothing is guessed — an
//! ingredient the walk could not follow keeps the name it has, and the steps say so.

use picus_parse::prelude::{ColumnSource, ColumnUse, ComputedKind};

use crate::model::{Computation, Ingredient};

/// Everything the computation is built from.
#[derive(Debug)]
pub struct Inputs<'a> {
    pub output: &'a str,
    pub expression: &'a str,
    pub kind: &'a ComputedKind,
    /// The view whose definition holds the expression; empty for the traced statement itself.
    pub computed_in: &'a str,
    /// The `FROM` clause of the projection the expression is written in.
    pub from: &'a str,
    /// Every occurrence of a column inside the expression.
    pub uses: &'a [ColumnUse],
    /// The distinct columns read, in the order `ingredients` lists them.
    pub reads: &'a [ColumnSource],
    pub ingredients: &'a [Ingredient],
}

pub fn build(inputs: &Inputs) -> Computation {
    let base_expression = on_base_tables(inputs);
    let mut tables: Vec<String> = Vec::new();
    for ingredient in inputs.ingredients {
        if let Some(base) = &ingredient.base {
            if !tables.contains(&base.relation) {
                tables.push(base.relation.clone());
            }
        }
    }
    let query = if inputs.from.is_empty() {
        format!("SELECT {} AS {}", inputs.expression, inputs.output)
    } else {
        format!("SELECT {} AS {}\n{}", inputs.expression, inputs.output, inputs.from)
    };
    Computation {
        expression: inputs.expression.to_string(),
        kind: inputs.kind.clone(),
        computed_in: inputs.computed_in.to_string(),
        steps: steps(inputs, &tables, &base_expression),
        base_expression,
        query,
        tables,
    }
}

/// The expression with each column written as the table column it was followed to.
///
/// Replaced back to front so the offsets of the places still to do stay true.
fn on_base_tables(inputs: &Inputs) -> String {
    let mut text = inputs.expression.to_string();
    let mut places: Vec<&ColumnUse> = inputs.uses.iter().collect();
    places.sort_by_key(|u| std::cmp::Reverse(u.start));
    for place in places {
        let base = inputs
            .reads
            .iter()
            .position(|read| *read == place.source)
            .and_then(|i| inputs.ingredients.get(i))
            .and_then(|ingredient| ingredient.base.as_ref());
        if let (Some(base), true) = (base, place.end <= text.len() && text.is_char_boundary(place.start) && text.is_char_boundary(place.end)) {
            text.replace_range(place.start..place.end, &base.qualified());
        }
    }
    text
}

/// An ingredient as a reader would name it: the table column when it has one.
fn named(ingredient: &Ingredient) -> String {
    match (&ingredient.base, ingredient.relation.is_empty()) {
        (Some(base), _) => base.qualified(),
        (None, false) => format!("{}.{}", ingredient.relation, ingredient.column),
        (None, true) => ingredient.column.clone(),
    }
}

fn list(ingredients: &[Ingredient]) -> String {
    ingredients.iter().map(named).collect::<Vec<_>>().join(", ")
}

/// What the kind of computation means for getting the value back, then what is left unknown.
fn steps(inputs: &Inputs, tables: &[String], base_expression: &str) -> Vec<String> {
    let parts = list(inputs.ingredients);
    let from_tables = tables.join(", ");
    let mut out = Vec::new();
    match inputs.kind {
        ComputedKind::Concatenation => {
            out.push(format!(
                "The value is its parts joined together. To change it, write the parts ({parts}) — the view \
                 puts them back together when it is read."
            ));
            out.push(format!("To get the same text without the view: {base_expression}"));
        }
        ComputedKind::Arithmetic => {
            out.push(format!(
                "The value is a calculation over {parts}. It is not stored anywhere, so to make it come out \
                 as you want, write the ingredients so that {base_expression} gives that value."
            ));
        }
        ComputedKind::Function(name) => {
            out.push(format!(
                "`{name}` transforms {parts}; the result has no column of its own. Write the ingredient, or \
                 compute the same call yourself: {base_expression}"
            ));
        }
        ComputedKind::Aggregate(name) => {
            let over = if from_tables.is_empty() { "the rows the view reads".to_string() } else { format!("the rows of {from_tables}") };
            out.push(format!(
                "`{name}` folds {over} into one value, so there is nothing to write to. Change the detail rows \
                 it is computed over, or recompute it with the query below, grouping as the view does."
            ));
        }
        ComputedKind::Window(name) => {
            out.push(format!(
                "`{name}` is computed across neighbouring rows (an `OVER` clause), so it depends on which rows \
                 are present and in what order. It cannot be written; recompute it with the query below."
            ));
        }
        ComputedKind::Case => {
            out.push(format!(
                "The value is chosen by a `CASE`: which branch applies depends on {parts}. To change it, change \
                 what the conditions test, or what the chosen branch reads. The same choice on the tables: \
                 {base_expression}"
            ));
        }
        ComputedKind::Cast => {
            out.push(format!(
                "The value is {parts} converted to another type. Write the original column; the view converts \
                 it again on read."
            ));
        }
        ComputedKind::Subquery => {
            out.push(
                "The value comes from a subquery that reads other rows. Recompute it with the query below, or \
                 write to the table the subquery reads."
                    .to_string(),
            );
        }
        ComputedKind::Comparison => {
            out.push(format!(
                "The value is a condition over {parts}, true or false for each row. Change what it tests to \
                 change the result: {base_expression}"
            ));
        }
        ComputedKind::Constant => {
            out.push("It is a literal written in the view: it comes from no table, so there is nothing to recover.".to_string());
        }
        ComputedKind::Other => {
            out.push(format!(
                "The value is computed from {}. Use the expression below on the tables to reproduce it.",
                if parts.is_empty() { "nothing Picus could name" } else { &parts }
            ));
        }
    }

    let unfollowed: Vec<String> = inputs
        .ingredients
        .iter()
        .filter(|i| i.base.is_none() && !i.computed)
        .map(named)
        .collect();
    if !unfollowed.is_empty() {
        out.push(format!(
            "Not followed to a table: {}. Trace the columns of that source to find where they are stored.",
            unfollowed.join(", ")
        ));
    }
    let nested: Vec<String> = inputs.ingredients.iter().filter(|i| i.computed).map(named).collect();
    if !nested.is_empty() {
        out.push(format!(
            "{} is itself computed in another view: trace that view's column to go one level deeper.",
            nested.join(", ")
        ));
    }
    if !inputs.computed_in.is_empty() {
        out.push(format!("The expression is written in the view {}; its definition is the place to read the rest.", inputs.computed_in));
    }
    out
}
