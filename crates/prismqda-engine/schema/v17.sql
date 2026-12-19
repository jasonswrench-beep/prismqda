-- Version 17: a dictionary of one's own, and a saved list of words to leave out of a count (decisions 223 and 224).
--
-- `dict_category` is a category of the researcher's dictionary, such as "Money", that gathers words and phrases.
--   name         Unique, whatever the capitals.
--   description  What the category is for, in the researcher's words.
--
-- `dict_entry` is one entry of a category.
--   entry        A word ("fare"), a phrase ("cost of living"), or a pattern with * and ? ("pric*"), as typed. It is matched as words,
--                without regard to capitals, as the word count reads them.
--   rule_out     1 for an entry that rules a match out: a match that lies inside one of these words or phrases is not counted
--                ("free" in Money, ruled out inside "free time").
--
-- A category is not tied to a code. Auto Code can take a category's entries as its search, and the researcher chooses the code and
-- decides each suggestion, so what a person coded is never mixed with what a list of words matched.
--
-- `text_leave_out` is the researcher's own list of words and phrases to leave out of the counts of Text Analytics (word frequencies,
-- phrases, topics), kept so it need not be typed again.

CREATE TABLE dict_category (
    id                  INTEGER PRIMARY KEY,
    name                TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(name)) > 0),
    description         TEXT NOT NULL DEFAULT '',
    created_at          TEXT NOT NULL
);

CREATE TABLE dict_entry (
    id                  INTEGER PRIMARY KEY,
    category_id         INTEGER NOT NULL REFERENCES dict_category(id) ON DELETE CASCADE,
    entry               TEXT NOT NULL COLLATE NOCASE CHECK (length(trim(entry)) > 0),
    rule_out            INTEGER NOT NULL DEFAULT 0 CHECK (rule_out IN (0, 1)),
    UNIQUE (category_id, entry, rule_out)
);

CREATE INDEX dict_entry_category ON dict_entry(category_id);

CREATE TABLE text_leave_out (
    id                  INTEGER PRIMARY KEY,
    phrase              TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(phrase)) > 0)
);
