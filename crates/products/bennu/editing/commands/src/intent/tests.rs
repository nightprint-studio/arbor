use super::corpus::{CORPUS, MORE, UNSEEN};
use super::*;

#[test]
fn shorthand_and_apostrophes_are_read_back() {
    assert_eq!(normalize("cm faccio x vedere gli errori?").0, ["come", "faccio", "per", "vedere", "gli", "errori"]);
    assert!(normalize("cm faccio?").1);
    assert_eq!(normalize("cos'è il ghost text").0, ["cosa", "è", "il", "ghost", "text"]);
    assert_eq!(normalize("xké nn parte").0, ["perché", "non", "parte"]);
}

#[test]
fn it_learns_its_own_corpus() {
    let (mut right, mut all) = (0, 0);
    for (intent, sentences) in CORPUS.iter().chain(MORE) {
        for s in *sentences {
            all += 1;
            if classify(s).intent == *intent {
                right += 1;
            }
        }
    }
    let accuracy = right as f32 / all as f32;
    assert!(accuracy >= 0.97, "corpus accuracy {accuracy:.3} ({right}/{all})");
}

#[test]
fn it_reads_sentences_it_never_saw() {
    let mut wrong = Vec::new();
    for (s, want) in UNSEEN {
        let p = classify(s);
        if p.intent != *want {
            wrong.push(format!("{s:?}: {:?} ({:.2}) instead of {want:?}", p.intent, p.confidence));
        }
    }
    let accuracy = 1.0 - wrong.len() as f32 / UNSEEN.len() as f32;
    eprintln!("unseen accuracy {accuracy:.3}\n{}", wrong.join("\n"));
    assert!(accuracy >= 0.93, "unseen accuracy {accuracy:.3}:\n{}", wrong.join("\n"));
}

#[test]
fn every_intent_is_read_on_its_unseen_sentences() {
    for intent in Intent::ALL {
        let cases: Vec<&(&str, Intent)> = UNSEEN.iter().filter(|(_, i)| *i == intent).collect();
        let right = cases.iter().filter(|(s, i)| classify(s).intent == *i).count();
        assert!(right * 3 >= cases.len() * 2, "{intent:?}: {right}/{}", cases.len());
    }
}

#[test]
fn typos_shorthand_and_dropped_words_do_not_change_the_answer() {
    for (plain, rough, want) in [
        ("come rinomino un metodo", "cm rinomno metodo", Intent::Docs),
        ("avvisami quando finisce la build", "avvsami qnd finise build", Intent::Watch),
        ("endpoint senza preauthorize", "endpint senza preautorize", Intent::Project),
        ("apri le impostazioni", "apri impostazoni", Intent::Action),
        ("lista messaggi bozza", "lsta msg bozza", Intent::Code),
        ("esegui i test e poi fai il push", "esegui test e poi push", Intent::Steps),
        ("mostra dal db i clienti di milano", "mostra dal db clienti milano", Intent::Data),
    ] {
        assert_eq!(classify(plain).intent, want, "{plain}");
        assert_eq!(classify(rough).intent, want, "{rough}");
    }
}

#[test]
fn probabilities_rank_and_the_runner_up_differs() {
    let p = classify("avvisami quando finisce la clean install");
    assert!(p.confidence >= p.second_confidence);
    assert_ne!(p.intent, p.second);
    assert!(p.confidence > 0.6, "a plain watch is a sure one: {p:?}");
}

#[test]
fn the_model_is_the_same_every_time() {
    let a = classify("quali getter mancano nella classe");
    let b = classify("quali getter mancano nella classe");
    assert_eq!(a, b);
}

#[test]
fn answering_is_fast() {
    warm_up();
    let started = std::time::Instant::now();
    for _ in 0..200 {
        let _ = classify("dimmi quando la pipeline di main fallisce e poi avvisami");
    }
    let each = started.elapsed() / 200;
    assert!(each < std::time::Duration::from_millis(5), "{each:?} per sentence");
}
