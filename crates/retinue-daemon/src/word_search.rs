//! Search by words for the agent tools (22 December 2026, finding C-09).
//!
//! `find_actions`, `retinue_actions`, `list_settings` and `settings_describe`
//! used to look for the whole query as one phrase, so "rename conversation"
//! found nothing while "conversation rename" might. Here a query is words in any
//! order: every word must match, a hit in the name counts more than one in the
//! description, and a few words the app uses for the same thing match each other
//! (employee and bot, conversation and session). When no row has every word, the
//! rows with some of them are returned and `every_word` says so; when no row has
//! any, `nearest` names the closest ones so a misspelt guess can be corrected.
//!
//! Pure and deterministic: no index, no state. The lists are a few hundred rows.

/// Words that carry no meaning in a query such as "how do I rename a chat".
const STOP: &[&str] = &["a", "an", "the", "to", "of", "for", "in", "on", "my", "me", "i", "and", "or", "with", "how", "do", "can", "is", "it", "all", "one"];

/// Words the app and its owner use for the same thing.
const SAME: &[&[&str]] = &[
    &["employee", "bot", "blob", "agent", "teammate"],
    &["conversation", "session", "chat", "thread"],
    &["schedule", "automation", "routine", "recurring"],
    &["project", "folder", "workspace"],
    &["limit", "quota", "usage"],
    &["delete", "remove", "purge", "erase"],
    &["stop", "cancel", "abort"],
    &["message", "prompt", "send"],
    &["group", "team"],
];

/// How many near matches an unanswered query names.
pub(crate) const NEAREST: usize = 5;
/// How alike two words must be (0 to 1) to be offered as a near match.
const NEAR_ENOUGH: f64 = 0.34;

/// What a search found: positions in the caller's list, best first.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Found {
    pub rows: Vec<usize>,
    /// Whether every word of the query matched each row. False means the rows
    /// hold only some of the words.
    pub every_word: bool,
    /// The closest names when nothing matched at all.
    pub nearest: Vec<usize>,
}

/// The words of a name or a sentence: split at anything that is not a letter or
/// a digit and at a capital inside a name (`setTier` is "set tier"), lower case.
pub(crate) fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut previous_lower = false;
    for ch in text.chars() {
        if !ch.is_alphanumeric() {
            if !word.is_empty() { out.push(std::mem::take(&mut word)); }
            previous_lower = false;
            continue;
        }
        if ch.is_uppercase() && previous_lower && !word.is_empty() { out.push(std::mem::take(&mut word)); }
        previous_lower = ch.is_lowercase() || ch.is_ascii_digit();
        word.extend(ch.to_lowercase());
    }
    if !word.is_empty() { out.push(word); }
    out
}

/// A word without its plural or verb ending, so "renames" meets "rename" and
/// "deleting" meets "delete". Deliberately small: a wrong stem would only
/// widen a search, never hide a row.
fn stem(word: &str) -> &str {
    for ending in ["ing", "es", "ed", "s", "e"] {
        if let Some(short) = word.strip_suffix(ending) {
            if short.len() >= 3 { return short; }
        }
    }
    word
}

/// How well one query word meets one word of a row: the same word, the same
/// stem, or the start of it (three letters at least).
fn meets(query: &str, word: &str) -> u32 {
    if query == word { return 4; }
    if stem(query) == stem(word) { return 3; }
    if query.len() >= 3 && word.starts_with(query) { return 2; }
    0
}

fn best(query: &str, row: &[String]) -> u32 {
    let direct = row.iter().map(|word| meets(query, word)).max().unwrap_or(0) * 2;
    if direct > 0 { return direct; }
    // A synonym counts, but less than the word itself.
    let Some(group) = SAME.iter().find(|group| group.iter().any(|word| stem(word) == stem(query))) else { return 0 };
    u32::from(group.iter().any(|same| row.iter().any(|word| stem(word) == stem(same))))
}

/// Searches `rows` of `(name, description)`. An empty query (or one of only
/// stop words) matches every row in the list's own order.
pub(crate) fn search(query: &str, rows: &[(&str, &str)]) -> Found {
    let all = words(query);
    let mut wanted: Vec<&String> = all.iter().filter(|word| !STOP.contains(&word.as_str())).collect();
    if wanted.is_empty() { wanted = all.iter().collect(); }
    if wanted.is_empty() { return Found { rows: (0..rows.len()).collect(), every_word: true, nearest: Vec::new() }; }
    let mut full: Vec<(u32, usize)> = Vec::new();
    let mut part: Vec<(usize, u32, usize)> = Vec::new();
    for (index, (name, text)) in rows.iter().enumerate() {
        let (name, text) = (words(name), words(text));
        let mut met = 0usize;
        let mut score = 0u32;
        for word in &wanted {
            // A word in the name says more than one in the sentence.
            let here = best(word, &name) * 4 + best(word, &text);
            if here > 0 { met += 1; }
            score += here;
        }
        if met == wanted.len() { full.push((score, index)); } else if met > 0 { part.push((met, score, index)); }
    }
    if !full.is_empty() {
        // Stable for equal scores, so the list's own order decides.
        full.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        return Found { rows: full.into_iter().map(|(_, index)| index).collect(), every_word: true, nearest: Vec::new() };
    }
    if !part.is_empty() {
        part.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
        return Found { rows: part.into_iter().map(|(_, _, index)| index).collect(), every_word: false, nearest: Vec::new() };
    }
    Found { rows: Vec::new(), every_word: false, nearest: nearest(query, &rows.iter().map(|(name, _)| *name).collect::<Vec<_>>()) }
}

/// The closest names to a text that names nothing, best first; empty when
/// nothing is alike.
pub(crate) fn nearest(text: &str, names: &[&str]) -> Vec<usize> {
    let wanted = words(text);
    let mut scored: Vec<(f64, usize)> = names.iter().enumerate().map(|(index, name)| {
        let name = words(name);
        // Each word of the query against its closest word of the name.
        let total: f64 = wanted.iter().map(|word| name.iter().map(|other| alike(word, other)).fold(0.0, f64::max)).sum();
        // A long name that shares one word with the text is a weaker match.
        (2.0 * total / (wanted.len() + name.len()).max(1) as f64, index)
    }).filter(|(score, _)| *score >= NEAR_ENOUGH).collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
    scored.into_iter().take(NEAREST).map(|(_, index)| index).collect()
}

/// How alike two words are, 0 to 1, by the edits that turn one into the other.
fn alike(a: &str, b: &str) -> f64 {
    if a == b { return 1.0; }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().take(40).collect(), b.chars().take(40).collect());
    let longest = a.len().max(b.len());
    if longest == 0 { return 0.0; }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let change = corner + usize::from(x != y);
            corner = row[j + 1];
            row[j + 1] = change.min(corner + 1).min(row[j] + 1);
        }
    }
    let score = 1.0 - row[b.len()] as f64 / longest as f64;
    if score < 0.5 { 0.0 } else { score }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: &[(&str, &str)] = &[
        ("session.prompt", "Starts a turn in an existing conversation."),
        ("session.rename", "Renames a conversation."),
        ("project.update", "Edits a project's name, folder or description."),
        ("automation.create", "Creates a scheduled automation."),
        ("agent.create", "Creates a bot with the settings it is given."),
        ("external.setTier", "Changes a level."),
    ];

    fn names(query: &str) -> Vec<&'static str> {
        search(query, ROWS).rows.into_iter().map(|index| ROWS[index].0).collect()
    }

    #[test]
    fn words_match_in_any_order_and_a_name_ranks_first() {
        assert_eq!(names("rename conversation"), ["session.rename"]);
        assert_eq!(names("conversation rename"), ["session.rename"]);
        assert_eq!(names("RENAME"), ["session.rename"]);
        assert_eq!(names("how do I rename a chat"), ["session.rename"], "stop words and synonyms");
        assert_eq!(names("create")[0], "automation.create", "equal scores keep the list's order");
        assert_eq!(names("tier"), ["external.setTier"], "a capital starts a word");
    }

    #[test]
    fn the_apps_two_words_for_one_thing_meet() {
        assert_eq!(names("create employee"), ["agent.create"]);
        assert_eq!(names("create schedule")[0], "automation.create");
        // The word itself still outranks its synonym.
        assert_eq!(names("session")[0], "session.prompt");
    }

    #[test]
    fn some_words_are_better_than_none_and_say_so() {
        let found = search("rename the spaceship", ROWS);
        assert!(!found.every_word);
        assert_eq!(ROWS[found.rows[0]].0, "session.rename");
    }

    #[test]
    fn a_misspelling_names_the_nearest_and_nonsense_names_nothing() {
        let found = search("sesion.renam", &ROWS[..3]);
        assert!(found.rows.is_empty() || !found.every_word || ROWS[found.rows[0]].0 == "session.rename");
        let closest = nearest("sesion.renmae", &ROWS.iter().map(|row| row.0).collect::<Vec<_>>());
        assert_eq!(ROWS[closest[0]].0, "session.rename");
        assert_eq!(search("zzzzqqqq", ROWS), Found::default());
    }

    #[test]
    fn an_empty_query_lists_everything_in_order() {
        assert_eq!(search("  ", ROWS).rows, (0..ROWS.len()).collect::<Vec<_>>());
    }
}
