//! The glob patterns of a server's file filters, as the protocol spells them: `*`,
//! `**`, `?`, `{a,b}` and `[a-z]` or `[!a-z]`.

/// Whether the path is named by the pattern, with or without regard to case.
pub(super) fn matches(pattern: &str, path: &str, ignore_case: bool) -> bool {
    let (pattern, path) = match ignore_case {
        true => (pattern.to_lowercase(), path.to_lowercase()),
        false => (pattern.to_owned(), path.to_owned()),
    };
    let path: Vec<char> = path.chars().collect();
    let all = expand(&pattern.chars().collect::<Vec<_>>());
    all.iter().any(|one| fits(one, &path))
}

/// The patterns that the first braces and those within them stand for.
fn expand(pattern: &[char]) -> Vec<Vec<char>> {
    let Some(open) = pattern.iter().position(|c| *c == '{') else {
        return vec![pattern.to_vec()];
    };
    let (mut depth, mut close, mut cuts) = (0, None, vec![open]);
    for (at, c) in pattern.iter().enumerate().skip(open) {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(at);
                    break;
                }
            }
            ',' if depth == 1 => cuts.push(at),
            _ => {}
        }
    }
    // Braces never closed are taken as they are.
    let Some(close) = close else {
        return vec![pattern.to_vec()];
    };
    cuts.push(close);
    let mut out = Vec::new();
    for part in cuts.windows(2) {
        let mut one = pattern[..open].to_vec();
        one.extend(&pattern[part[0] + 1..part[1]]);
        one.extend(&pattern[close + 1..]);
        out.extend(expand(&one));
    }
    out
}

fn fits(pattern: &[char], path: &[char]) -> bool {
    let Some(first) = pattern.first() else {
        return path.is_empty();
    };
    let within = |rest: &[char]| !path.is_empty() && path[0] != '/' && fits(rest, &path[1..]);
    match first {
        '*' if pattern.get(1) == Some(&'*') => {
            let rest = &pattern[pattern.iter().take_while(|c| **c == '*').count()..];
            // `**/` also stands for no directory at all.
            let (rest, dirs) = match rest.first() {
                Some('/') => (&rest[1..], true),
                _ => (rest, false),
            };
            (0..=path.len()).any(|at| {
                let whole = !dirs || at == 0 || path[at - 1] == '/';
                whole && fits(rest, &path[at..])
            })
        }
        '*' => {
            let slash = path.iter().position(|c| *c == '/').unwrap_or(path.len());
            (0..=slash).any(|at| fits(&pattern[1..], &path[at..]))
        }
        '?' => within(&pattern[1..]),
        '[' => match class(pattern) {
            Some((len, any)) => {
                !path.is_empty() && path[0] != '/' && any(path[0]) && {
                    fits(&pattern[len..], &path[1..])
                }
            }
            None => path.first() == Some(first) && fits(&pattern[1..], &path[1..]),
        },
        _ => path.first() == Some(first) && fits(&pattern[1..], &path[1..]),
    }
}

/// How long the class at the start of the pattern is, and what it takes.
#[allow(clippy::type_complexity)]
fn class(pattern: &[char]) -> Option<(usize, Box<dyn Fn(char) -> bool>)> {
    let close = pattern.iter().skip(2).position(|c| *c == ']')? + 2;
    let not = matches!(pattern[1], '!' | '^');
    let members = pattern[1 + usize::from(not)..close].to_vec();
    let any = move |c: char| {
        let mut at = 0;
        let mut found = false;
        while at < members.len() {
            let (low, high) = match members.get(at + 1..at + 3) {
                Some(['-', high]) => {
                    at += 3;
                    (members[at - 3], *high)
                }
                _ => {
                    at += 1;
                    (members[at - 1], members[at - 1])
                }
            };
            found |= low <= c && c <= high;
        }
        found != not
    };
    Some((close + 1, Box::new(any)))
}

#[cfg(test)]
mod tests {
    use super::matches;

    fn yes(pattern: &str, path: &str) -> bool {
        matches(pattern, path, false)
    }

    #[test]
    fn stars_stop_at_a_slash_unless_there_are_two() {
        assert!(yes("/p/*.rs", "/p/a.rs"));
        assert!(!yes("/p/*.rs", "/p/src/a.rs"));
        assert!(yes("/p/**/*.rs", "/p/src/deep/a.rs"));
        assert!(yes("/p/**/*.rs", "/p/a.rs"));
        assert!(yes("**/*.rs", "/p/a.rs"));
        assert!(yes("/p/**", "/p/a/b"));
        assert!(!yes("/p/**/*.rs", "/p/a.toml"));
    }

    #[test]
    fn a_mark_takes_one_character_and_braces_and_classes_choose() {
        assert!(yes("/p/?.rs", "/p/a.rs"));
        assert!(!yes("/p/?.rs", "/p/ab.rs"));
        assert!(yes("/p/*.{rs,toml}", "/p/Cargo.toml"));
        assert!(yes("/p/{a,b/{c,d}}.rs", "/p/b/d.rs"));
        assert!(!yes("/p/*.{rs,toml}", "/p/a.md"));
        assert!(yes("/p/[a-c]x", "/p/bx"));
        assert!(!yes("/p/[a-c]x", "/p/dx"));
        assert!(yes("/p/[!a-c]x", "/p/dx"));
        assert!(yes("/p/[ab]x", "/p/ax"));
    }

    #[test]
    fn case_is_ignored_when_asked() {
        assert!(!yes("/p/*.RS", "/p/a.rs"));
        assert!(matches("/p/*.RS", "/p/a.rs", true));
    }
}
