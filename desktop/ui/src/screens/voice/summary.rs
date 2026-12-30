//! Who is live, as a sentence (web voice/roomSummary.ts).

use gelabber_i18n::voice as texts;

/// "Mia", "Mia und Lena", "Mia, Lena und Kim", "Mia, Lena und 2 weitere".
pub fn name_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => texts::names_two(a, b),
        [a, b, c] => texts::names_three(a, b, c),
        [a, b, ..] => texts::names_more(a, b, &(names.len() - 2).to_string()),
    }
}

/// [`name_list`] after "mit", in the dative: "Mia, Lena und 2 weiteren".
pub fn name_list_dative(names: &[String]) -> String {
    match names {
        [a, b, _, _, ..] => texts::names_more_dative(a, b, &(names.len() - 2).to_string()),
        _ => name_list(names),
    }
}

/// The viewer among the names of [`live_sentence`]: "Du" / "You".
pub fn you_name() -> String {
    texts::names_you().to_owned()
}

/// "Mia ist live", "Mia und Lena sind live", "Du bist live", "Du und Mia
/// seid live". With `own`, the first name is the viewer's ([`you_name`]).
pub fn live_sentence(names: &[String], own: bool) -> String {
    let list = name_list(names);
    match (own, names.len() == 1) {
        (true, true) => texts::is_live_self(&list),
        (true, false) => texts::is_live_self_and_others(&list),
        (false, true) => texts::is_live_one(&list),
        (false, false) => texts::is_live_many(&list),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn who_is_live_reads_as_a_sentence() {
        let four = s(&["Mia", "Lena", "Kim", "Tom"]);
        assert_eq!(name_list(&four), "Mia, Lena und 2 weitere");
        assert_eq!(live_sentence(&four[..1], false), "Mia ist live");
        assert_eq!(live_sentence(&four[..2], false), "Mia und Lena sind live");
        let mine = [you_name(), "Mia".to_owned()];
        assert_eq!(live_sentence(&mine[..1], true), "Du bist live");
        assert_eq!(live_sentence(&mine, true), "Du und Mia seid live");
    }

    #[test]
    fn who_is_live_reads_as_a_sentence_in_english() {
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let four = s(&["Mia", "Lena", "Kim", "Tom"]);
        assert_eq!(name_list(&four), "Mia, Lena and 2 more");
        assert_eq!(live_sentence(&four[..1], false), "Mia is live");
    }
}
