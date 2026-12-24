/// English lemmatization and morphological fallback table.
/// Covers common irregular English verbs, nouns, adjectives, and regular inflectional suffixes,
/// plus parsing of ECDICT's `exchange` field (`0:lemma`, `p:`, `d:`, `i:`, `3:`, `r:`, `t:`, `s:`).

const IRREGULAR_LEMMAS: &[(&str, &str)] = &[
    // Irregular verbs
    ("was", "be"),
    ("were", "be"),
    ("been", "be"),
    ("am", "be"),
    ("is", "be"),
    ("are", "be"),
    ("went", "go"),
    ("gone", "go"),
    ("goes", "go"),
    ("had", "have"),
    ("has", "have"),
    ("did", "do"),
    ("done", "do"),
    ("does", "do"),
    ("said", "say"),
    ("made", "make"),
    ("knew", "know"),
    ("known", "know"),
    ("took", "take"),
    ("taken", "take"),
    ("saw", "see"),
    ("seen", "see"),
    ("came", "come"),
    ("thought", "think"),
    ("got", "get"),
    ("gotten", "get"),
    ("gave", "give"),
    ("given", "give"),
    ("found", "find"),
    ("told", "tell"),
    ("became", "become"),
    ("left", "leave"),
    ("felt", "feel"),
    ("brought", "bring"),
    ("began", "begin"),
    ("begun", "begin"),
    ("kept", "keep"),
    ("held", "hold"),
    ("wrote", "write"),
    ("written", "write"),
    ("stood", "stand"),
    ("heard", "hear"),
    ("meant", "mean"),
    ("met", "meet"),
    ("ran", "run"),
    ("paid", "pay"),
    ("sat", "sit"),
    ("spoke", "speak"),
    ("spoken", "speak"),
    ("led", "lead"),
    ("grew", "grow"),
    ("grown", "grow"),
    ("lost", "lose"),
    ("fell", "fall"),
    ("fallen", "fall"),
    ("sent", "send"),
    ("built", "build"),
    ("understood", "understand"),
    ("drew", "draw"),
    ("drawn", "draw"),
    ("broke", "break"),
    ("broken", "break"),
    ("spent", "spend"),
    ("rose", "rise"),
    ("risen", "rise"),
    ("drove", "drive"),
    ("driven", "drive"),
    ("bought", "buy"),
    ("wore", "wear"),
    ("worn", "wear"),
    ("chose", "choose"),
    ("chosen", "choose"),
    ("taught", "teach"),
    ("caught", "catch"),
    ("fought", "fight"),
    ("sought", "seek"),
    ("swam", "swim"),
    ("swum", "swim"),
    ("flew", "fly"),
    ("flown", "fly"),
    ("threw", "throw"),
    ("thrown", "throw"),
    ("forgave", "forgive"),
    ("forgiven", "forgive"),
    ("forgot", "forget"),
    ("forgotten", "forget"),
    ("shook", "shake"),
    ("shaken", "shake"),
    ("stole", "steal"),
    ("stolen", "steal"),
    ("froze", "freeze"),
    ("frozen", "freeze"),
    ("woke", "wake"),
    ("woken", "wake"),
    ("bit", "bite"),
    ("bitten", "bite"),
    ("hid", "hide"),
    ("hidden", "hide"),
    ("ridden", "ride"),
    ("rode", "ride"),
    ("sung", "sing"),
    ("sang", "sing"),
    ("sank", "sink"),
    ("sunk", "sink"),
    ("drank", "drink"),
    ("drunk", "drink"),
    ("rang", "ring"),
    ("rung", "ring"),
    ("slept", "sleep"),
    ("swept", "sweep"),
    ("dealt", "deal"),
    ("lent", "lend"),
    ("bent", "bend"),
    ("lit", "light"),
    ("won", "win"),
    ("hung", "hang"),
    ("dug", "dig"),
    ("stuck", "stick"),
    ("struck", "strike"),
    ("spun", "spin"),
    ("swore", "swear"),
    ("sworn", "swear"),
    ("tore", "tear"),
    ("torn", "tear"),
    ("bore", "bear"),
    ("borne", "bear"),
    ("born", "bear"),
    ("arose", "arise"),
    ("arisen", "arise"),
    ("withdrew", "withdraw"),
    ("withdrawn", "withdraw"),
    ("underwent", "undergo"),
    ("undergone", "undergo"),
    // Irregular plurals
    ("men", "man"),
    ("women", "woman"),
    ("children", "child"),
    ("feet", "foot"),
    ("teeth", "tooth"),
    ("geese", "goose"),
    ("mice", "mouse"),
    ("lice", "louse"),
    ("oxen", "ox"),
    ("people", "person"),
    ("phenomena", "phenomenon"),
    ("criteria", "criterion"),
    ("analyses", "analysis"),
    ("bases", "basis"),
    ("crises", "crisis"),
    ("hypotheses", "hypothesis"),
    ("theses", "thesis"),
    ("indices", "index"),
    ("matrices", "matrix"),
    ("appendices", "appendix"),
    ("foci", "focus"),
    ("alumni", "alumnus"),
    ("nuclei", "nucleus"),
    ("stimuli", "stimulus"),
    ("syllabi", "syllabus"),
    ("fungi", "fungus"),
    ("cacti", "cactus"),
    ("data", "datum"),
    ("media", "medium"),
    ("strata", "stratum"),
    ("curricula", "curriculum"),
    ("memoranda", "memorandum"),
    ("leaves", "leaf"),
    ("lives", "life"),
    ("knives", "knife"),
    ("wives", "wife"),
    ("wolves", "wolf"),
    ("shelves", "shelf"),
    ("halves", "half"),
    ("thieves", "thief"),
    // Irregular comparatives & superlatives
    ("better", "good"),
    ("best", "good"),
    ("worse", "bad"),
    ("worst", "bad"),
    ("farther", "far"),
    ("farthest", "far"),
    ("further", "far"),
    ("furthest", "far"),
    ("elder", "old"),
    ("eldest", "old"),
    ("less", "little"),
    ("least", "little"),
];

pub fn lookup_irregular_lemma(word_lower: &str) -> Option<&'static str> {
    IRREGULAR_LEMMAS
        .iter()
        .find_map(|&(inflected, lemma)| (inflected == word_lower).then_some(lemma))
}

/// Extract base lemma(s) from an ECDICT `exchange` string like `0:go/1:p` or `p:went/d:gone`.
pub fn parse_ecdict_exchange_lemmas(exchange: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in exchange.split('/') {
        let trimmed = part.trim();
        if let Some(lemma) = trimmed.strip_prefix("0:") {
            let clean = lemma.trim().to_ascii_lowercase();
            if !clean.is_empty() && !out.contains(&clean) {
                out.push(clean);
            }
        }
    }
    out
}

/// Generate ordered morphological lemma candidates for an English word (excluding the word itself).
pub fn generate_lemma_candidates(word: &str) -> Vec<String> {
    let lower = word.trim().to_ascii_lowercase();
    let mut out = Vec::new();
    if lower.len() < 2 {
        return out;
    }

    let mut push = |candidate: String| {
        if candidate.len() >= 2 && candidate != lower && !out.contains(&candidate) {
            out.push(candidate);
        }
    };

    if let Some(irreg) = lookup_irregular_lemma(&lower) {
        push(irreg.to_string());
    }

    if let Some(stem) = lower.strip_suffix("ies") {
        if stem.len() >= 2 {
            push(format!("{stem}y"));
        }
    }
    if let Some(stem) = lower.strip_suffix("ied") {
        if stem.len() >= 2 {
            push(format!("{stem}y"));
        }
    }
    if let Some(stem) = lower.strip_suffix("ier") {
        if stem.len() >= 2 {
            push(format!("{stem}y"));
        }
    }
    if let Some(stem) = lower.strip_suffix("iest") {
        if stem.len() >= 2 {
            push(format!("{stem}y"));
        }
    }
    if let Some(stem) = lower.strip_suffix("ves") {
        if stem.len() >= 2 {
            push(format!("{stem}f"));
            push(format!("{stem}fe"));
        }
    }
    if let Some(stem) = lower.strip_suffix("es") {
        if stem.len() >= 2 {
            push(stem.to_string());
            push(format!("{stem}e"));
        }
    }
    if let Some(stem) = lower.strip_suffix('s') {
        if !lower.ends_with("ss") && stem.len() >= 2 {
            push(stem.to_string());
        }
    }
    if let Some(stem) = lower.strip_suffix("ing") {
        if stem.len() >= 2 {
            push(stem.to_string());
            push(format!("{stem}e"));
            if has_doubled_trailing_consonant(stem) {
                push(stem[..stem.len() - 1].to_string());
            }
        }
    }
    if let Some(stem) = lower.strip_suffix("ed") {
        if stem.len() >= 2 {
            push(stem.to_string());
            push(format!("{stem}e"));
            if has_doubled_trailing_consonant(stem) {
                push(stem[..stem.len() - 1].to_string());
            }
        }
    }
    if let Some(stem) = lower.strip_suffix("er") {
        if stem.len() >= 2 {
            push(stem.to_string());
            push(format!("{stem}e"));
            if has_doubled_trailing_consonant(stem) {
                push(stem[..stem.len() - 1].to_string());
            }
        }
    }
    if let Some(stem) = lower.strip_suffix("est") {
        if stem.len() >= 2 {
            push(stem.to_string());
            push(format!("{stem}e"));
            if has_doubled_trailing_consonant(stem) {
                push(stem[..stem.len() - 1].to_string());
            }
        }
    }
    if let Some(stem) = lower.strip_suffix("ly") {
        if stem.len() >= 3 {
            push(stem.to_string());
            if let Some(i_stem) = stem.strip_suffix('i') {
                push(format!("{i_stem}y"));
            }
        }
    }

    out
}

fn has_doubled_trailing_consonant(stem: &str) -> bool {
    let bytes = stem.as_bytes();
    if bytes.len() < 3 {
        return false;
    }
    let last = bytes[bytes.len() - 1];
    let prev = bytes[bytes.len() - 2];
    last == prev && last.is_ascii_alphabetic() && !matches!(last, b'a' | b'e' | b'i' | b'o' | b'u')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_irregulars_and_regular_inflections() {
        assert!(generate_lemma_candidates("went").contains(&"go".to_string()));
        assert!(generate_lemma_candidates("sanctioned").contains(&"sanction".to_string()));
        assert!(generate_lemma_candidates("running").contains(&"run".to_string()));
        assert!(generate_lemma_candidates("mice").contains(&"mouse".to_string()));
        assert!(generate_lemma_candidates("better").contains(&"good".to_string()));
        assert!(generate_lemma_candidates("studies").contains(&"study".to_string()));
        assert!(generate_lemma_candidates("analyses").contains(&"analysis".to_string()));
    }

    #[test]
    fn parses_ecdict_exchange_lemma_tag() {
        assert_eq!(parse_ecdict_exchange_lemmas("0:go/1:p"), vec!["go"]);
        assert_eq!(
            parse_ecdict_exchange_lemmas("p:sanctioned/d:sanctioned/0:sanction"),
            vec!["sanction"]
        );
    }
}
