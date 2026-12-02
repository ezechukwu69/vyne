//! The `vyne://board[/<project>[/<card>]]` links that open the Board, or one of its cards.

/// What a `vyne://board` link names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardLink {
    pub project: Option<String>,
    /// For M39 to open; the Board window does not use it yet.
    pub card: Option<String>,
}

/// Reads a link. Names are taken as they are written: no percent-decoding, so a name
/// holding `%` or a control character is refused rather than guessed at.
pub fn parse_board_link(url: &str) -> Option<BoardLink> {
    let rest = url.strip_prefix("vyne://board")?;
    let rest = match rest.strip_prefix('/') {
        Some(rest) => rest,
        None if rest.is_empty() => rest,
        None => return None,
    };
    let mut names = rest.split('/');
    let mut next = || match names.next() {
        None | Some("") => Some(None),
        Some(name) if name.chars().any(|c| c.is_control() || c == '%') => None,
        Some(name) => Some(Some(name.to_owned())),
    };
    let (project, card) = (next()?, next()?);
    // A trailing slash is allowed; anything more is not.
    let tidy = names.all(|name| name.is_empty()) && !(project.is_none() && card.is_some());
    tidy.then_some(BoardLink { project, card })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_name_a_project_and_a_card() {
        let link = |project: Option<&str>, card: Option<&str>| {
            Some(BoardLink {
                project: project.map(str::to_owned),
                card: card.map(str::to_owned),
            })
        };
        assert_eq!(parse_board_link("vyne://board"), link(None, None));
        assert_eq!(parse_board_link("vyne://board/"), link(None, None));
        assert_eq!(parse_board_link("vyne://board/p"), link(Some("p"), None));
        assert_eq!(parse_board_link("vyne://board/p/"), link(Some("p"), None));
        assert_eq!(
            parse_board_link("vyne://board/p/c-1"),
            link(Some("p"), Some("c-1"))
        );
        for bad in [
            "",
            "vyne://",
            "vyne://boards",
            "vyne://boardx/p",
            "vyne://other/p",
            "http://board/p",
            "vyne://board//c",
            "vyne://board/p/c/extra",
            "vyne://board/p%2Fq",
            "vyne://board/p/c\n",
        ] {
            assert_eq!(parse_board_link(bad), None, "{bad:?}");
        }
    }
}
