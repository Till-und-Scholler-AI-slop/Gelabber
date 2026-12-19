//! What the words of a message search look for: the query a person types, as
//! conditions on a text. A word matches its forms in German and English, the
//! last word typed also the words it begins, and text in quotes only itself.

use sqlx::{PgPool, Postgres, QueryBuilder};

use crate::error::ApiError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Exact,
    Forms,
    /// The last word, perhaps still being typed: its forms, and what it
    /// begins.
    Beginning,
}

#[derive(Debug, PartialEq, Eq)]
struct Term<'q> {
    text: &'q str,
    kind: Kind,
    excluded: bool,
}

/// The alternatives between `or`, each of terms that all have to hold.
/// `-` leaves a term out.
fn parse(q: &str) -> Vec<Vec<Term<'_>>> {
    let mut groups = vec![Vec::new()];
    let mut rest = q.trim();
    while !rest.is_empty() {
        let after_minus = rest
            .strip_prefix('-')
            .filter(|r| !r.starts_with(char::is_whitespace));
        let excluded = after_minus.is_some();
        let start = after_minus.unwrap_or(rest);
        let quoted = start.strip_prefix('"').and_then(|r| r.split_once('"'));
        let (text, kind, next) = match quoted {
            Some((text, next)) => (text, Kind::Exact, next),
            None => {
                // A quote nobody closed yet is no quote.
                let start = start.trim_start_matches('"');
                let end = start
                    .find(|c: char| c.is_whitespace() || c == '"')
                    .unwrap_or(start.len());
                let (text, next) = start.split_at(end);
                let last = next.is_empty() && !excluded;
                let kind = if last { Kind::Beginning } else { Kind::Forms };
                (text, kind, next)
            }
        };
        if kind != Kind::Exact && !excluded && text.eq_ignore_ascii_case("or") {
            groups.push(Vec::new());
        } else if !text.is_empty() {
            let group = groups.last_mut().expect("at least one group");
            group.push(Term {
                text,
                kind,
                excluded,
            });
        }
        rest = next.trim_start();
    }
    groups
}

/// A lexeme with its position in the term.
type Lexeme = (String, i16);

/// What a term reads as in each configuration of `message_words`.
#[derive(Default)]
struct Forms {
    simple: Vec<Lexeme>,
    stemmed: [Vec<Lexeme>; 2],
}

/// `'lexeme'` as tsquery syntax, with `:*` for a beginning.
fn quoted(lexeme: &str, beginning: bool) -> String {
    let escaped = lexeme.replace('\\', "\\\\").replace('\'', "''");
    format!("'{escaped}'{}", if beginning { ":*" } else { "" })
}

/// The lexemes in their order and distance, `None` without any.
fn phrase(lexemes: &[Lexeme], beginning: bool) -> Option<String> {
    let mut query = String::new();
    let mut before = None;
    for (lexeme, at) in lexemes {
        if let Some(before) = before {
            query += &format!(" <{}> ", at - before);
        }
        query += &quoted(lexeme, beginning);
        before = Some(at);
    }
    before.map(|_| query)
}

fn joined(parts: &[String], operator: &str) -> Option<String> {
    (!parts.is_empty()).then(|| parts.join(operator))
}

/// Conditions on one text that all hold.
#[derive(Debug, Default)]
struct Alternative {
    /// A tsquery on `message_words`, which has an index.
    forms: Option<String>,
    /// A tsquery on the words as they are written.
    exact: Option<String>,
}

impl Alternative {
    fn is_empty(&self) -> bool {
        self.forms.is_none() && self.exact.is_none()
    }
}

pub(super) struct Words {
    wanted: Vec<Alternative>,
    /// What a single word of a hit is marked for.
    marks: Vec<Alternative>,
}

impl Words {
    pub(super) async fn read(db: &PgPool, q: &str) -> Result<Self, ApiError> {
        let groups = parse(q);
        let texts: Vec<&str> = groups.iter().flatten().map(|t| t.text).collect();
        let lexemes: Vec<(i64, i32, String, i16)> = sqlx::query_as(
            "SELECT t.n, c.n, l.lexeme, p.at
             FROM unnest($1::text[]) WITH ORDINALITY t(text, n)
             CROSS JOIN (VALUES (0, 'pg_catalog.simple'::regconfig),
                                (1, 'pg_catalog.german'),
                                (2, 'pg_catalog.english')) c(n, config)
             CROSS JOIN LATERAL unnest(to_tsvector(c.config, t.text)) l
             CROSS JOIN LATERAL unnest(l.positions) p(at)
             ORDER BY t.n, c.n, p.at",
        )
        .bind(&texts)
        .fetch_all(db)
        .await?;
        let mut forms: Vec<Forms> = texts.iter().map(|_| Forms::default()).collect();
        for (term, config, lexeme, at) in lexemes {
            let form = &mut forms[term as usize - 1];
            match config {
                0 => form.simple.push((lexeme, at)),
                n => form.stemmed[n as usize - 1].push((lexeme, at)),
            }
        }
        let mut forms = forms.iter();
        let mut any_form = Vec::new();
        let mut any_exact = Vec::new();
        let mut wanted = Vec::new();
        for group in &groups {
            let mut all_forms = Vec::new();
            let mut all_exact = Vec::new();
            for (term, form) in group.iter().zip(&mut forms) {
                let not = if term.excluded { "!" } else { "" };
                if term.kind == Kind::Exact {
                    let Some(phrase) = phrase(&form.simple, false) else {
                        continue;
                    };
                    all_exact.push(format!("{not}({phrase})"));
                    if !term.excluded {
                        // Through the index to the texts with its words.
                        let words = form.simple.iter().map(|(l, _)| quoted(l, false));
                        all_forms.extend(words.clone());
                        any_exact.extend(words);
                    }
                    continue;
                }
                let beginning = term.kind == Kind::Beginning;
                let mut phrases: Vec<String> =
                    phrase(&form.simple, beginning).into_iter().collect();
                phrases.extend(form.stemmed.iter().filter_map(|l| phrase(l, false)));
                let Some(either) = joined(&phrases, " | ") else {
                    continue;
                };
                all_forms.push(format!("{not}({either})"));
                if !term.excluded {
                    any_form.extend(form.simple.iter().map(|(l, _)| quoted(l, beginning)));
                    let stemmed = form.stemmed.iter().flatten();
                    any_form.extend(stemmed.map(|(l, _)| quoted(l, false)));
                }
            }
            wanted.push(Alternative {
                forms: joined(&all_forms, " & "),
                exact: joined(&all_exact, " & "),
            });
        }
        let mut marks = vec![
            Alternative {
                forms: joined(&any_form, " | "),
                exact: None,
            },
            Alternative {
                forms: None,
                exact: joined(&any_exact, " | "),
            },
        ];
        wanted.retain(|a| !a.is_empty());
        marks.retain(|a| !a.is_empty());
        Ok(Self { wanted, marks })
    }

    /// Adds the condition that the text `column` has these words. Without a
    /// single word, as in `!?`, no text has them.
    pub(super) fn push(&self, sql: &mut QueryBuilder<Postgres>, column: &str) {
        push_any(sql, &self.wanted, column);
    }

    /// Which words of `texts` the search matched, in lower case: those the
    /// clients mark.
    pub(super) async fn matched_in(
        &self,
        db: &PgPool,
        texts: impl Iterator<Item = &str>,
    ) -> Result<Vec<String>, ApiError> {
        if self.marks.is_empty() {
            return Ok(Vec::new());
        }
        let mut words: Vec<String> = texts
            .flat_map(|text| text.split(|c: char| !c.is_alphanumeric()))
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect();
        words.sort_unstable();
        words.dedup();
        let mut sql = QueryBuilder::new("SELECT word FROM unnest(");
        sql.push_bind(words).push("::text[]) word WHERE ");
        push_any(&mut sql, &self.marks, "word");
        Ok(sql.build_query_scalar().fetch_all(db).await?)
    }
}

fn push_any(sql: &mut QueryBuilder<Postgres>, alternatives: &[Alternative], column: &str) {
    sql.push("(false");
    for Alternative { forms, exact } in alternatives {
        sql.push(" OR (true");
        // Where no index helps the cheaper one goes first.
        if let Some(query) = exact {
            sql.push(format_args!(
                " AND to_tsvector('pg_catalog.simple', {column}) @@ "
            ));
            sql.push_bind(query.clone()).push("::tsquery");
        }
        if let Some(query) = forms {
            sql.push(format_args!(" AND message_words({column}) @@ "));
            sql.push_bind(query.clone()).push("::tsquery");
        }
        sql.push(")");
    }
    sql.push(")");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(q: &str) -> Vec<Vec<(&str, Kind, bool)>> {
        let groups = parse(q);
        groups
            .iter()
            .map(|g| g.iter().map(|t| (t.text, t.kind, t.excluded)).collect())
            .collect()
    }

    #[test]
    fn only_the_last_word_typed_is_a_beginning() {
        assert_eq!(
            terms("gute Spie"),
            [[
                ("gute", Kind::Forms, false),
                ("Spie", Kind::Beginning, false)
            ]]
        );
        assert_eq!(
            terms("Snacks \"am Abend\""),
            [[
                ("Snacks", Kind::Forms, false),
                ("am Abend", Kind::Exact, false)
            ]]
        );
        assert_eq!(
            terms("Snacks -Chi"),
            [[("Snacks", Kind::Forms, false), ("Chi", Kind::Forms, true)]]
        );
    }

    #[test]
    fn quotes_minus_and_or_are_read_as_before() {
        assert_eq!(
            terms("a -\"b c\" OR \"or\""),
            [
                vec![("a", Kind::Forms, false), ("b c", Kind::Exact, true)],
                vec![("or", Kind::Exact, false)]
            ]
        );
        // Nobody closed the quote yet.
        assert_eq!(
            terms("\"am Aben"),
            [[("am", Kind::Forms, false), ("Aben", Kind::Beginning, false)]]
        );
        assert_eq!(
            terms("a - b\""),
            [[
                ("a", Kind::Forms, false),
                ("-", Kind::Forms, false),
                ("b", Kind::Forms, false)
            ]]
        );
        assert!(terms("-").concat().is_empty());
        assert_eq!(terms("\" \""), [[(" ", Kind::Exact, false)]]);
        assert_eq!(terms("\"-\""), [[("-", Kind::Exact, false)]]);
        assert!(terms("\"\"").concat().is_empty());
    }
}
