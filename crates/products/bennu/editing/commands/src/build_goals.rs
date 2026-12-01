//! A build said with its goals and, maybe, where: `clean install di geneweb-repo`, `mvn package del modulo core`,
//! `esegui clean verify sul progetto ordini`, `gradle clean build`.
//!
//! The words name Maven phases or Gradle tasks; the place is a name the window resolves (a project of the workspace, a
//! module of the open one). Nothing here knows the projects: the action carries the goals and the name as said.

use serde::Serialize;

use crate::outcome::{reason, ActionHit, Outcome};
use crate::said::Said;

/// What to run, and where — `target` as the user said it, resolved by the window.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BuildGoals {
    pub goals: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// Maven's lifecycle phases and Gradle's everyday tasks.
const GOALS: &[&str] = &["clean", "validate", "compile", "test", "package", "verify", "install", "deploy", "site", "build", "assemble", "check"];
/// The tool, said: enough on its own to make one goal a build.
const TOOLS: &[&str] = &["mvn", "maven", "gradle", "gradlew", "./gradlew", "mvnw", "./mvnw"];
/// Words before the goals that only say *do it*.
const LEADING: &[&str] = &[
    "esegui", "lancia", "avvia", "fai", "fammi", "rifai", "run", "do", "start", "launch", "la", "il", "lo", "un", "una", "the", "a",
];
/// Words between goals.
const JOINS: &[&str] = &["e", "and", "+", "poi", "then"];
/// Words that open the place.
const PLACE: &[&str] = &[
    "di", "del", "dello", "della", "dei", "su", "sul", "sullo", "sulla", "per", "nel", "nello", "nella", "in", "on", "for", "of", "da", "dal", "dalla",
];
/// The nouns a place may be announced by.
const NOUNS: &[&str] = &["progetto", "modulo", "project", "module", "repo", "repository", "sottoprogetto", "subproject"];
/// `questo progetto`: the open one, which is no target at all.
const THIS: &[&str] = &["questo", "this", "corrente", "current"];

impl BuildGoals {
    pub fn title(&self) -> String {
        let goals = self.goals.join(" ");
        match &self.target {
            Some(t) => format!("Build: {goals} su «{t}»"),
            None => format!("Build: {goals}"),
        }
    }

    pub fn outcome(&self) -> Outcome {
        let arg = serde_json::to_string(self).unwrap_or_default();
        let why = match &self.target {
            Some(t) => format!("i goal di build «{}», eseguiti su «{t}»", self.goals.join(" ")),
            None => format!("i goal di build «{}», sul progetto aperto", self.goals.join(" ")),
        };
        Outcome::Actions { hits: vec![ActionHit { id: "build-goals".into(), title: self.title(), score: 1.0, arg: Some(arg) }], why: vec![reason(why, 0.95)], confidence: 0.95 }
    }
}

/// The build, when the command is one.
pub fn read(text: &str) -> Option<Outcome> {
    goals(text).map(|g| g.outcome())
}

fn goals(text: &str) -> Option<BuildGoals> {
    let s = Said::new(text);
    let mut i = 0;
    let mut tool = false;
    while let Some(w) = s.low.get(i) {
        if TOOLS.contains(&w.as_str()) {
            tool = true;
        } else if !LEADING.contains(&w.as_str()) || GOALS.contains(&w.as_str()) {
            break;
        }
        i += 1;
    }
    let mut found: Vec<String> = Vec::new();
    while let Some(w) = s.low.get(i) {
        if GOALS.contains(&w.as_str()) {
            found.push(w.clone());
        } else if !(JOINS.contains(&w.as_str()) && !found.is_empty() && s.low.get(i + 1).is_some_and(|n| GOALS.contains(&n.as_str()))) {
            break;
        }
        i += 1;
    }
    if found.is_empty() {
        return None;
    }
    let (target, noun) = place(&s, i)?;
    // `test di OrderService` runs a test class; `clean`, `check` alone are too common a word: a lone goal is a build
    // only when the tool or a project/module is said
    if found.len() == 1 && !tool && !noun {
        return None;
    }
    Some(BuildGoals { goals: found, target })
}

/// What follows the goals: nothing, `questo progetto`, or `di/del progetto/sul modulo <name>`. `None` when other words
/// follow, which are not a place — and then this is not a build. The flag says a noun announced it.
fn place(s: &Said, from: usize) -> Option<(Option<String>, bool)> {
    if from >= s.low.len() {
        return Some((None, false));
    }
    let mut i = from;
    if PLACE.contains(&s.low[i].as_str()) {
        i += 1;
    }
    while s.low.get(i).is_some_and(|w| matches!(w.as_str(), "il" | "lo" | "la" | "the" | "l'")) {
        i += 1;
    }
    let noun = s.low.get(i).is_some_and(|w| NOUNS.contains(&w.as_str()));
    if s.low.get(i).is_some_and(|w| THIS.contains(&w.as_str())) && s.low.get(i + 1).is_some_and(|w| NOUNS.contains(&w.as_str())) && i + 2 == s.low.len() {
        return Some((None, true));
    }
    if noun {
        i += 1;
    }
    // the name: one word as written (`geneweb-repo`, `core`, `services/api`)
    if i + 1 != s.raw.len() || (i == from && !noun) {
        return None;
    }
    let name = s.raw[i].trim_matches(['\'', '`', '.']);
    let plain = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | '\\' | ':'));
    plain.then(|| (Some(name.to_string()), noun))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(text: &str) -> Option<(Vec<&'static str>, Option<String>)> {
        goals(text).map(|b| (b.goals.iter().map(|g| GOALS.iter().find(|k| *k == g).copied().unwrap()).collect(), b.target))
    }

    #[test]
    fn goals_with_a_place() {
        assert_eq!(g("clean install di geneweb-repo"), Some((vec!["clean", "install"], Some("geneweb-repo".into()))));
        assert_eq!(g("clean install del progetto geneweb-repo"), Some((vec!["clean", "install"], Some("geneweb-repo".into()))));
        assert_eq!(g("esegui la clean install sul modulo core"), Some((vec!["clean", "install"], Some("core".into()))));
        assert_eq!(g("mvn package di ordini"), Some((vec!["package"], Some("ordini".into()))));
        assert_eq!(g("run clean verify on project billing"), Some((vec!["clean", "verify"], Some("billing".into()))));
        assert_eq!(g("gradle clean build"), Some((vec!["clean", "build"], None)));
        assert_eq!(g("clean e install di geneweb-repo"), Some((vec!["clean", "install"], Some("geneweb-repo".into()))));
    }

    #[test]
    fn this_project_is_the_open_one() {
        assert_eq!(g("clean install di questo progetto"), Some((vec!["clean", "install"], None)));
        assert_eq!(g("fai la clean install"), Some((vec!["clean", "install"], None)));
    }

    #[test]
    fn a_lone_goal_needs_the_tool_or_a_project() {
        assert_eq!(g("test di OrderService"), None, "a test class");
        assert_eq!(g("esegui i test di OrderService"), None);
        assert_eq!(g("test del modulo core"), Some((vec!["test"], Some("core".into()))));
        assert_eq!(g("mvn test"), Some((vec!["test"], None)));
        assert_eq!(g("clean"), None);
    }

    #[test]
    fn other_words_are_not_a_build() {
        assert_eq!(g("clean install poi avvia ordini"), None, "a sequence, the steps' reader");
        assert_eq!(g("cosa fa il pulsante clean install"), None);
        assert_eq!(g("avvisami quando finisce la clean install"), None);
        assert_eq!(g("compila il progetto"), None);
    }

    #[test]
    fn the_action_carries_goals_and_target() {
        match read("clean install di geneweb-repo") {
            Some(Outcome::Actions { hits, .. }) => {
                assert_eq!(hits[0].id, "build-goals");
                assert_eq!(hits[0].arg.as_deref(), Some(r#"{"goals":["clean","install"],"target":"geneweb-repo"}"#));
            }
            other => panic!("{other:?}"),
        }
    }
}
