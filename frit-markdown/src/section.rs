//! The names of a text's sections, which links lead to: those that GitHub gives their headings.

use std::collections::HashMap;

/// The index of the heading that a link to the section `name` leads to, of a text whose headings are `headings`. `name`
/// is as it is written in the link, so it can have percent-encoded characters.
pub(crate) fn find(headings: impl IntoIterator<Item = String>, name: &str) -> Option<usize> {
    let name = simplified(&decoded(name));
    if name.is_empty() {
        return None;
    }
    // How many headings had each name, with the numbers that make them differ.
    let mut names: HashMap<String, usize> = HashMap::new();
    headings.into_iter().position(|heading| {
        let plain = simplified(heading.trim());
        let mut unique = plain.clone();
        // A heading can be called what another's name with a number is, so the next number may be taken.
        let mut count = names.get(&plain).copied();
        while let Some(number) = count {
            unique = format!("{plain}-{}", number + 1);
            names.insert(plain.clone(), number + 1);
            count = names.contains_key(&unique).then_some(number + 1);
        }
        names.insert(unique.clone(), 0);
        unique == name
    })
}

/// `text` in lowercase, without what isn't in the names of sections, and with a `-` for each space.
///
/// GitHub also keeps characters that combine with the one before, such as some vowel signs, which the standard library
/// can't tell. They are left out of the headings' names and of the one looked for, so both are still the same.
fn simplified(text: &str) -> String {
    (text.chars().flat_map(char::to_lowercase))
        .filter_map(|character| match character {
            ' ' | '\n' => Some('-'),
            '-' | '_' => Some(character),
            _ => character.is_alphanumeric().then_some(character),
        })
        .collect()
}

/// `text` with its percent-encoded characters decoded.
fn decoded(text: &str) -> String {
    let digit = |byte: Option<&u8>| byte.and_then(|byte| char::from(*byte).to_digit(16));
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && let (Some(high), Some(low)) = (digit(bytes.get(index + 1)), digit(bytes.get(index + 2)))
        {
            decoded.push((high * 16 + low) as u8);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(headings: &[&str], name: &str) -> Option<usize> {
        find(headings.iter().map(|heading| heading.to_string()), name)
    }

    #[test]
    fn names_are_githubs() {
        for (heading, name) in [
            ("Installing", "installing"),
            ("What's new in 0.2?", "whats-new-in-02"),
            ("Drag & drop", "drag--drop"),
            ("The `snake_case` way - explained", "the-snake_case-way---explained"),
            ("🚀 Features", "-features"),
            ("⚙\u{fe0f} Settings", "%EF%B8%8F-settings"),
            ("Über uns", "über-uns"),
            ("Über uns", "%C3%BCber-uns"),
            ("हिन्दी", "हिन्दी"),
            ("安装", "安装"),
        ] {
            assert_eq!(index(&["Other", heading], name), Some(1), "{heading}");
        }
    }

    #[test]
    fn repeated_names_have_numbers() {
        let headings = ["Usage", "Notes", "Usage", "Usage", "Notes 1", "Notes"];
        assert_eq!(index(&headings, "usage"), Some(0));
        assert_eq!(index(&headings, "usage-1"), Some(2));
        assert_eq!(index(&headings, "usage-2"), Some(3));
        assert_eq!(index(&headings, "usage-3"), None);
        // The number that would be next is another heading's.
        assert_eq!(index(&headings, "notes-1"), Some(4));
        assert_eq!(index(&headings, "notes-2"), Some(5));
    }

    #[test]
    fn unknown_names_lead_nowhere() {
        assert_eq!(index(&["Usage", "!"], "use"), None);
        assert_eq!(index(&["Usage", "!"], ""), None);
        assert_eq!(index(&["Usage"], "%zz%"), None);
        assert_eq!(index(&[], "usage"), None);
    }
}
