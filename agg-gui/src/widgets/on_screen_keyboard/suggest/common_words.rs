//! The most common English words, most common first, for ranking inside the
//! dictionary's top band.
//!
//! SCOWL's bands (see `dictionary.rs`) say how common a word is only to
//! within a few thousand words: "the", "then" and "thaw"-class words would
//! otherwise tie, and a phone offers "the" first. This list, written for
//! this crate from general knowledge of English word frequency, orders the
//! words a person types most. `Dictionary::parse` turns a word's place here
//! into a frequency penalty below the band's; words missing from the
//! dictionary are ignored. Its last group holds the common contractions,
//! so "youd" finds "you'd" before "your"; other contractions ("ne'er",
//! "h'm") keep their SCOWL band. The rank goes to the exact spelling only, so
//! the names "Will" and "Good" stay below "will" and "good".

#[rustfmt::skip]
pub const COMMON_WORDS: &[&str] = &[
    // 1-40.
    "the", "I", "to", "and", "a", "you", "it", "of", "is", "that", "in", "for", "on", "this",
    "be", "have", "with", "are", "not", "was", "my", "we", "but", "so", "can", "just", "if",
    "do", "at", "me", "what", "all", "it's", "I'm", "don't", "like", "they", "your", "will",
    "there",
    // 41-80.
    "get", "about", "one", "know", "he", "she", "or", "from", "as", "out", "up", "how", "would",
    "think", "good", "no", "yes", "go", "time", "when", "see", "now", "them", "here", "want",
    "make", "then", "more", "need", "an", "by", "thanks", "thank", "please", "where", "why",
    "who", "really", "right", "well",
    // 81-120.
    "going", "some", "his", "her", "him", "our", "us", "their", "could", "should", "been",
    "were", "had", "has", "did", "does", "said", "say", "very", "much", "too", "also", "back",
    "after", "only", "other", "than", "these", "those", "work", "new", "day", "people",
    "because", "any", "way", "even", "first", "look", "into",
    // 121-160.
    "come", "over", "take", "use", "two", "year", "give", "most", "still", "can't", "didn't",
    "that's", "I'll", "let's", "what's", "hello", "okay", "sure", "sorry", "love", "today",
    "tomorrow", "until", "again", "always", "never", "something", "nothing", "anything",
    "great", "little", "long", "down", "off", "last", "next", "same", "keep", "help", "home",
    // 161 on: contractions people type without the apostrophe and expect back.
    "I've", "I'd", "you're", "you'll", "you've", "you'd", "we're", "we'll", "we've", "they're",
    "they'll", "they've", "he's", "she's", "he'll", "she'll", "it'll", "isn't", "aren't",
    "wasn't", "weren't", "won't", "wouldn't", "couldn't", "shouldn't", "doesn't", "haven't",
    "hasn't", "there's", "who's", "where's", "here's", "y'all", "how's", "that'll", "what'd",
    "hadn't", "mustn't", "needn't",
];

/// The `'s` contractions kept in the list from every size (`dictionary.rs`'s
/// generator keeps exactly these): never treated as a noun's possessive.
#[rustfmt::skip]
pub const S_CONTRACTIONS: &[&str] = &[
    "he's", "she's", "it's", "that's", "what's", "who's", "where's", "here's", "there's", "how's",
    "when's", "why's", "let's",
];

/// Chat words no dictionary lists but people type and mean: the engine
/// treats them as known (never autocorrected) and suggests them, through its
/// vocabulary (see `engine.rs`), so they are never exported as learned.
#[rustfmt::skip]
pub const CHAT_WORDS: &[&str] = &[
    "ok", "okay", "hmm", "thx", "lol", "btw", "omg", "idk", "imo", "tbh", "brb", "np", "pls",
    "plz", "yeah", "yep", "nope", "haha", "gonna", "wanna", "gotta", "kinda", "sorta", "ugh",
    "yay", "hey", "bye",
];
