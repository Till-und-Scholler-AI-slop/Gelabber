//! Polls (GEL-90; `poll.*` and `system.*` in web/src/i18n/catalogs/chat.ts):
//! the card, its dialogs and the line of the result.

use crate::{Locale, get, intl, plural};

crate::strings! {
    /// The paperclip where it opens a menu.
    attach = "Anhängen" | "Attach";
    attach_file = "Datei" | "File";
    poll = "Umfrage" | "Poll";
    command_about = "Umfrage erstellen" | "Create a poll";

    // The dialog that creates one.
    create_title = "Umfrage erstellen" | "Create poll";
    question = "Frage" | "Question";
    /// Names an answer in a refusal of the server's.
    answers = "Antwort" | "Answer";
    answer_count = "Eine Umfrage braucht 2 bis 10 Antworten." | "A poll needs 2 to 10 answers.";
    add_answer = "Antwort hinzufügen" | "Add answer";
    allow_multiple = "Mehrere Antworten erlauben" | "Allow multiple answers";
    duration = "Dauer" | "Duration";
    duration_hour = "1 Stunde" | "1 hour";
    duration_day = "1 Tag" | "1 day";
    duration_three_days = "3 Tage" | "3 days";
    duration_week = "1 Woche" | "1 week";
    create = "Erstellen" | "Create";

    // The card.
    hint_one = "Wähle eine Antwort" | "Choose one answer";
    hint_multiple = "Mehrere Antworten möglich" | "You can choose several answers";
    no_votes = "Noch keine Stimmen" | "No votes yet";
    ends_soon = "Endet gleich" | "Ends in a moment";
    ended = "Beendet" | "Ended";
    winner = "Gewonnen" | "Winner";
    end = "Umfrage beenden" | "End poll";
    end_title = "Umfrage beenden?" | "End poll?";
    end_message = "Danach kann niemand mehr abstimmen." | "After that, nobody can vote.";
    vote_failed = "Deine Stimme wurde nicht gespeichert." | "Your vote was not saved.";
    end_failed = "Die Umfrage wurde nicht beendet." | "The poll was not ended.";
    voters_failed = "Die Stimmen konnten nicht geladen werden." | "Couldn’t load the votes.";
    has_ended = "Diese Umfrage ist beendet." | "This poll has ended.";

    show_poll = "Umfrage ansehen" | "Show poll";
}

/// "Antwort {n}"
pub fn answer(n: usize) -> String {
    match get() {
        Locale::De => format!("Antwort {n}"),
        Locale::En => format!("Answer {n}"),
    }
}

/// "Antwort {n} entfernen"
pub fn remove_answer(n: usize) -> String {
    match get() {
        Locale::De => format!("Antwort {n} entfernen"),
        Locale::En => format!("Remove answer {n}"),
    }
}

/// "1 Stimme" / "{n} Stimmen"
pub fn votes(count: u64) -> String {
    let n = intl::count(count);
    match get() {
        Locale::De => format!("{n} {}", plural(count, "Stimme", "Stimmen")),
        Locale::En => format!("{n} {}", plural(count, "vote", "votes")),
    }
}

/// "50 %", an answer's part of the voters.
pub fn share(percent: u32) -> String {
    match get() {
        Locale::De => format!("{percent} %"),
        Locale::En => format!("{percent}%"),
    }
}

/// "{n} Personen haben abgestimmt", or that nobody has yet.
pub fn voted(people: u64) -> String {
    if people == 0 {
        return no_votes().into();
    }
    let n = intl::count(people);
    match get() {
        Locale::De => plural(
            people,
            "1 Person hat abgestimmt".into(),
            format!("{n} Personen haben abgestimmt"),
        ),
        Locale::En => plural(people, "1 person voted".into(), format!("{n} people voted")),
    }
}

/// "Noch {n} Minuten", "Noch {n} Stunden", "Noch {n} Tage" for the minutes
/// left, the started one counted. Rounded up, so a poll never says less than
/// it has; "Endet gleich" in the last minute.
pub fn time_left(minutes: u64) -> String {
    let (count, de, en) = match minutes {
        0 | 1 => return ends_soon().into(),
        2..60 => (minutes, ("Minute", "Minuten"), ("minute", "minutes")),
        60..1440 => (
            minutes.div_ceil(60),
            ("Stunde", "Stunden"),
            ("hour", "hours"),
        ),
        _ => (minutes.div_ceil(1440), ("Tag", "Tage"), ("day", "days")),
    };
    match get() {
        Locale::De => format!("Noch {count} {}", plural(count, de.0, de.1)),
        Locale::En => format!("{count} {} left", plural(count, en.0, en.1)),
    }
}

/// "Blockierte Person" / "{n} blockierte Personen": the fold at the end of
/// the voters.
pub fn folded(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            "Blockierte Person".into(),
            format!("{count} blockierte Personen"),
        ),
        Locale::En => plural(
            count,
            "Blocked person".into(),
            format!("{count} blocked people"),
        ),
    }
}

/// "Stimmen für „{answer}“"
pub fn votes_for(answer: &str) -> String {
    match get() {
        Locale::De => format!("Stimmen für „{answer}“"),
        Locale::En => format!("Votes for “{answer}”"),
    }
}

/// "Umfrage: {question}" in one line of text.
pub fn summary(question: &str) -> String {
    match get() {
        Locale::De => format!("Umfrage: {question}"),
        Locale::En => format!("Poll: {question}"),
    }
}

/// The line under an ended poll: what it asked and who won.
pub fn ended_line(question: &str, winners: &[&str]) -> String {
    let quoted: Vec<String> = winners
        .iter()
        .map(|winner| match get() {
            Locale::De => format!("„{winner}“"),
            Locale::En => format!("“{winner}”"),
        })
        .collect();
    let result = match (get(), quoted.as_slice()) {
        (Locale::De, []) => "Niemand hat abgestimmt.".into(),
        (Locale::En, []) => "Nobody voted.".into(),
        (Locale::De, [one]) => format!("Gewonnen hat {one}."),
        (Locale::En, [one]) => format!("The winner is {one}."),
        (Locale::De, [first @ .., last]) => {
            format!("Gleichstand zwischen {} und {last}.", first.join(", "))
        }
        (Locale::En, [first @ .., last]) => {
            format!("It is a tie between {} and {last}.", first.join(", "))
        }
    };
    match get() {
        Locale::De => format!("Die Umfrage „{question}“ ist beendet. {result}"),
        Locale::En => format!("The poll “{question}” has ended. {result}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::on_this_thread;

    #[test]
    fn the_time_left_is_rounded_up() {
        let _de = on_this_thread(Locale::De);
        for (minutes, text) in [
            (1, "Endet gleich"),
            (2, "Noch 2 Minuten"),
            (59, "Noch 59 Minuten"),
            (60, "Noch 1 Stunde"),
            (61, "Noch 2 Stunden"),
            (1440, "Noch 1 Tag"),
            (1441, "Noch 2 Tage"),
            (7 * 1440, "Noch 7 Tage"),
        ] {
            assert_eq!(time_left(minutes), text, "{minutes}");
        }
    }

    #[test]
    fn the_result_names_the_winner_a_tie_or_nobody() {
        let _en = on_this_thread(Locale::En);
        let result = |winners: &[&str]| ended_line("Lunch?", winners);
        let start = "The poll “Lunch?” has ended.";
        assert_eq!(result(&[]), format!("{start} Nobody voted."));
        assert_eq!(result(&["A"]), format!("{start} The winner is “A”."));
        drop(_en);
        let _de = on_this_thread(Locale::De);
        assert_eq!(
            ended_line("Essen?", &["a", "b", "c"]),
            "Die Umfrage „Essen?“ ist beendet. Gleichstand zwischen „a“, „b“ und „c“."
        );
    }
}
