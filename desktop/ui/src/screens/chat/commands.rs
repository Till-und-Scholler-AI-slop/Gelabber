//! Slash commands in the composer (GEL-85; web/src/messages/commands.ts): a
//! draft that starts with "/" and a name runs one instead of going out as a
//! message. A new command is one entry in `COMMANDS` here and one in the web
//! client; both are held to commands.cases.json next to it. So are the two
//! text commands (GEL-340): "s/old/new" edits my last message, and "+" with
//! an emoji reacts to the newest one.

use gelabber_client::parse_emoji_token;
use gelabber_i18n::{chat as texts, polls};

use super::emoji;
use super::markdown::{self, Block, Inline};

/// What a draft does when it is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    Send(String),
    /// Opens the GIF picker with this search.
    Gif(String),
    /// Opens the conversation with who has this name.
    Message(String),
    /// In my last message, `by` takes the place of the first `find`; both as
    /// they are sent.
    Replace {
        find: String,
        by: String,
    },
    /// The emoji goes on the newest message.
    React(String),
    /// Opens "Umfrage erstellen" with this question.
    Poll(String),
    /// A command that lacks the text it needs.
    Incomplete,
    Unknown,
}

/// Where the draft is written and what its author may do there.
#[derive(Clone, Copy, Debug)]
pub struct CommandContext {
    pub gifs: bool,
    pub polls: bool,
}

/// Turns the names and emoji codes of a text into what is sent.
type Wire<'a> = &'a dyn Fn(&str) -> String;

pub struct Command {
    pub name: &'static str,
    /// What it does, in one line of the list.
    pub about: fn() -> &'static str,
    /// Where this is false the command is not listed, and unknown when typed.
    available: fn(CommandContext) -> bool,
    run: fn(&str, Wire) -> Plan,
}

/// ¯\_(ツ)_/¯ as the message markdown reads it.
const SHRUG: &str = r"¯\\\_(ツ)\_/¯";

const COMMANDS: [Command; 6] = [
    Command {
        name: "gif",
        about: texts::commands_about_gif,
        available: |context| context.gifs,
        run: |args, _| Plan::Gif(args.to_owned()),
    },
    Command {
        name: "poll",
        about: polls::command_about,
        available: |context| context.polls,
        run: |args, _| Plan::Poll(args.to_owned()),
    },
    Command {
        name: "spoiler",
        about: texts::commands_about_spoiler,
        available: |_| true,
        run: |args, wire| formatted(&wire(args), Inline::Spoiler, &["||"]),
    },
    Command {
        name: "me",
        about: texts::commands_about_me,
        available: |_| true,
        run: |args, wire| formatted(&wire(args), Inline::Em, &["*", "_"]),
    },
    Command {
        name: "shrug",
        about: texts::commands_about_shrug,
        available: |_| true,
        run: |args, wire| {
            Plan::Send(if args.is_empty() {
                SHRUG.to_owned()
            } else {
                format!("{} {SHRUG}", wire(args))
            })
        },
    },
    Command {
        name: "msg",
        about: texts::commands_about_msg,
        available: |_| true,
        run: |args, _| Plan::Message(args.strip_prefix('@').unwrap_or(args).to_owned()),
    },
];

fn available(context: CommandContext) -> impl Iterator<Item = &'static Command> {
    COMMANDS.iter().filter(move |c| (c.available)(context))
}

/// `commandName`: the command name `draft` starts with, known or not: the
/// letters after the "/" up to a space or the end, none for a "/" so far.
/// "/home/x" and "/ text" are text.
pub fn command_name(draft: &str) -> Option<&str> {
    let rest = draft.strip_prefix('/')?;
    let name = rest.split(char::is_whitespace).next().unwrap_or_default();
    let typed = rest.is_empty() || !name.is_empty();
    (typed && name.chars().all(char::is_alphabetic)).then_some(name)
}

/// The commands whose name starts with `query`.
pub fn suggestions(query: &str, context: CommandContext) -> impl Iterator<Item = &'static Command> {
    let typed = query.to_lowercase();
    available(context).filter(move |c| c.name.starts_with(&typed))
}

fn find(name: &str, context: CommandContext) -> Option<&'static Command> {
    let name = name.to_lowercase();
    available(context).find(|c| c.name == name)
}

/// Whether `name`, as `command_name` gives it, is no command.
pub fn is_unknown(name: &str, context: CommandContext) -> bool {
    !name.is_empty() && find(name, context).is_none()
}

/// The text command `draft` is; `None` for any other text, one with a space
/// in front too.
fn text_command(draft: &str, wire: Wire) -> Option<Plan> {
    if let Some((find, by)) = draft.strip_prefix("s/").and_then(|it| it.split_once('/')) {
        return (!find.is_empty() && !by.contains('/')).then(|| Plan::Replace {
            find: wire(find),
            by: wire(by),
        });
    }
    let typed = draft.starts_with('+').then(|| wire(draft))?;
    let emoji = typed.strip_prefix('+')?.trim_end();
    let one = emoji::only_emoji(emoji) == Some(1) || parse_emoji_token(emoji).is_some();
    (one && !emoji.starts_with(char::is_whitespace)).then(|| Plan::React(emoji.to_owned()))
}

/// `planDraft`: what sending `draft` does; with files or a GIF `attached`, a
/// text command is text.
pub fn plan(draft: &str, context: CommandContext, wire: Wire, attached: bool) -> Plan {
    match command_name(draft) {
        Some(name) if !name.is_empty() => match find(name, context) {
            Some(command) => (command.run)(draft[1 + name.len()..].trim(), wire),
            None => Plan::Unknown,
        },
        _ if draft.starts_with("//") => Plan::Send(wire(&draft[1..])),
        _ => (!attached)
            .then(|| text_command(draft, wire))
            .flatten()
            .unwrap_or_else(|| Plan::Send(wire(draft))),
    }
}

/// `literalDraft`: the draft that sends `text` as it is.
pub fn literal_draft(text: String) -> String {
    let command = command_name(&text).is_some_and(|name| !name.is_empty());
    if command || text.starts_with("//") {
        format!("/{text}")
    } else if text.starts_with("+:") || text_command(&text, &str::to_owned).is_some() {
        // A `:name:` behind the "+" may become an emoji. The space does not
        // go out: a message is sent trimmed.
        format!(" {text}")
    } else {
        text
    }
}

/// `replaceFirst`: `content` with `by` in the place of the first `find`,
/// compared letter by letter; `None` without one. What is only part of a
/// mention's, a channel's, a time's or an emoji's token is no match: nobody
/// sees that text.
pub fn replace_first(content: &str, find: &str, by: &str) -> Option<String> {
    let chars: Vec<char> = content.chars().collect();
    let find: Vec<char> = find.chars().collect();
    let tokens: Vec<_> = (0..chars.len())
        .filter_map(|i| markdown::token_at(&chars, i).map(|(_, len)| i..i + len))
        .collect();
    let at = (0..chars.len()).find(|&at| {
        let end = at + find.len();
        let cuts = |token: &std::ops::Range<usize>| {
            at < token.end && end > token.start && (at > token.start || end < token.end)
        };
        chars[at..].starts_with(&find) && !tokens.iter().any(cuts)
    })?;
    let (head, rest) = (&chars[..at], &chars[at + find.len()..]);
    Some(
        head.iter()
            .chain(&by.chars().collect::<Vec<_>>())
            .chain(rest)
            .collect(),
    )
}

/// `text` inside the first of `marks` that formats all of it and leaves the
/// formatting in it as it was; where none does, what is in its way is
/// escaped.
fn formatted(text: &str, node: fn(Vec<Inline>) -> Inline, marks: &[&str]) -> Plan {
    let inner = text.trim();
    if inner.is_empty() {
        return Plan::Incomplete;
    }
    let whole = [Block::Paragraph(vec![node(markdown::parse_inline(inner))])];
    // Around a code block a spoiler holds blocks.
    let around = [Block::Spoiler(markdown::parse_message(inner))];
    let sent = marks
        .iter()
        .map(|mark| format!("{mark}{inner}{mark}"))
        .find(|sent| {
            let blocks = markdown::parse_message(sent);
            blocks == whole || (marks == ["||"] && blocks == around)
        });
    Plan::Send(sent.unwrap_or_else(|| {
        let mark = marks[0];
        let char = mark.chars().next().unwrap_or_default();
        format!("{mark}{}{mark}", escape_marks(inner, char))
    }))
}

/// `text` with a backslash before all that could end a format marked with
/// `mark`: the character itself, code, a quote or other marked line, and a
/// backslash that would escape the closing mark. An address holding such a
/// character no longer is a link.
fn escape_marks(text: &str, mark: char) -> String {
    let breaks = |c: char| matches!(c, '\\' | '`') || c == mark;
    let mut out = String::with_capacity(text.len() + 8);
    for (n, line) in text.split('\n').enumerate() {
        let mut rest = line;
        if n > 0 {
            out.push('\n');
            if markdown::line_prefix(line) > 0 {
                let at = line
                    .find(|c: char| !matches!(c, ' ' | '\t') && !c.is_ascii_digit())
                    .unwrap_or_default();
                let marker = line[at..].chars().next().map_or(0, char::len_utf8);
                out.push_str(&line[..at]);
                out.push('\\');
                out.push_str(&line[at..at + marker]);
                rest = &line[at + marker..];
            }
        }
        let mut chars = rest.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            let escapes = |next: char| !next.is_alphanumeric() && !next.is_whitespace();
            if c == '\\'
                && let Some((_, next)) = chars.next_if(|(_, next)| escapes(*next))
            {
                out.extend([c, next]);
                continue;
            }
            let address = rest[i..].strip_prefix("://").is_some_and(|address| {
                let end = address.find(char::is_whitespace).unwrap_or(address.len());
                address[..end].contains(breaks)
            });
            if breaks(c) || address {
                out.push('\\');
            }
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    const ALL: CommandContext = CommandContext {
        gifs: true,
        polls: true,
    };

    fn planned(draft: &str) -> Plan {
        plan(draft, ALL, &str::to_owned, false)
    }

    #[derive(Deserialize)]
    struct Case {
        draft: String,
        send: Option<String>,
        gif: Option<String>,
        message: Option<String>,
        replace: Option<(String, String)>,
        react: Option<String>,
        /// Files or a GIF wait beside the draft.
        #[serde(default)]
        attached: bool,
        poll: Option<String>,
        #[serde(default)]
        incomplete: bool,
        #[serde(default)]
        unknown: bool,
    }

    #[test]
    fn drafts_do_what_they_do_in_the_web_client() {
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../../../../web/src/messages/commands.cases.json"
        ))
        .expect("the shared cases");
        for case in cases {
            let wanted = case
                .send
                .map(Plan::Send)
                .or(case.gif.map(Plan::Gif))
                .or(case.message.map(Plan::Message))
                .or(case.replace.map(|(find, by)| Plan::Replace { find, by }))
                .or(case.react.map(Plan::React))
                .or(case.poll.map(Plan::Poll))
                .or(case.incomplete.then_some(Plan::Incomplete))
                .or(case.unknown.then_some(Plan::Unknown));
            let planned = plan(&case.draft, ALL, &str::to_owned, case.attached);
            assert_eq!(Some(planned), wanted, "{}", case.draft);
        }
    }

    #[derive(Deserialize)]
    struct ReplaceCase {
        r#in: String,
        find: String,
        by: String,
        out: Option<String>,
    }

    #[test]
    fn the_first_match_is_replaced_as_in_the_web_client() {
        let cases: Vec<ReplaceCase> = serde_json::from_str(include_str!(
            "../../../../../web/src/messages/replace.cases.json"
        ))
        .expect("the shared cases");
        for case in cases {
            let replaced = replace_first(&case.r#in, &case.find, &case.by);
            assert_eq!(replaced, case.out, "{} in {}", case.find, case.r#in);
        }
    }

    /// Every text of up to four of the parts in a row stays whole.
    #[test]
    fn a_format_holds_all_of_any_text() {
        const PARTS: [&str; 12] = [
            "a",
            " ",
            "\n",
            "*",
            "_",
            "||",
            "\\",
            "`",
            "> ",
            "- ",
            "https://a.example/",
            "```",
        ];
        let mut texts = vec![String::new()];
        let mut last = 0;
        for _ in 0..4 {
            let from = std::mem::replace(&mut last, texts.len());
            for i in from..last {
                for part in PARTS {
                    texts.push(format!("{}{part}", texts[i]));
                }
            }
        }
        for text in texts {
            for command in ["/spoiler", "/me"] {
                let Plan::Send(sent) = planned(&format!("{command} {text}")) else {
                    continue;
                };
                let blocks = markdown::parse_message(&sent);
                let whole = match blocks.as_slice() {
                    [Block::Spoiler(_)] => command == "/spoiler",
                    [Block::Paragraph(nodes)] => match nodes.as_slice() {
                        [Inline::Spoiler(_)] => command == "/spoiler",
                        [Inline::Em(_)] => command == "/me",
                        _ => false,
                    },
                    _ => false,
                };
                assert!(whole, "{command} {text:?} → {sent:?}");
            }
        }
    }

    #[test]
    fn a_server_without_gifs_or_polls_has_no_command_for_them() {
        let without = CommandContext {
            gifs: false,
            polls: false,
        };
        assert!(suggestions("", without).all(|c| !matches!(c.name, "gif" | "poll")));
        for draft in ["/gif cats", "/poll Pizza?"] {
            assert_eq!(plan(draft, without, &str::to_owned, false), Plan::Unknown);
        }
    }

    #[test]
    fn a_message_taken_back_may_hold_an_emojis_name() {
        let token = "<:party:0190f7a2-0000-7000-8000-0000000000e1>";
        let wire = |text: &str| text.replace(":party:", token);
        let draft = literal_draft("+:party:".to_owned());
        assert_eq!(
            plan(&draft, ALL, &wire, false),
            Plan::Send(format!(" +{token}"))
        );
    }

    #[test]
    fn a_message_taken_back_is_sent_again_as_it_was() {
        for text in [
            "/me winkt",
            "/foo",
            "//x",
            "/home/x",
            "Hallo",
            "/",
            "s/a/b",
            "+👍",
        ] {
            let Plan::Send(sent) = planned(&literal_draft(text.to_owned())) else {
                panic!("{text} is a command again");
            };
            assert_eq!(sent.trim(), text);
        }
    }
}
