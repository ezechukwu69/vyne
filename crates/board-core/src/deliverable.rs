//! A deliverable (M39): what the user wants built, with its acceptance criteria. Cards of
//! it share a slug, a worktree and a branch.

use serde::{Deserialize, Serialize};

use crate::valid_slug;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deliverable {
    pub slug: String,
    pub title: String,
    pub description: String,
    pub criteria: Vec<String>,
    pub tags: Vec<String>,
    /// The agent (and model) every card of it is given, over any rule.
    pub agent: Option<String>,
    pub model: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DeliverableError {
    #[error("{0:?} is not a slug: use a-z, 0-9 and -")]
    Slug(String),
    #[error("a deliverable needs a title of 1 to 200 characters")]
    Title,
    #[error("the description is at most 16 KiB, and there are at most 50 criteria and 20 tags")]
    Size,
}

impl Deliverable {
    pub fn check(&self) -> Result<(), DeliverableError> {
        if !valid_slug(&self.slug) {
            return Err(DeliverableError::Slug(self.slug.clone()));
        }
        if self.title.trim().is_empty() || self.title.chars().count() > 200 {
            return Err(DeliverableError::Title);
        }
        if self.description.len() > 16 * 1024
            || self.criteria.len() > 50
            || self.criteria.iter().any(|c| c.len() > 500)
            || self.tags.len() > 20
        {
            return Err(DeliverableError::Size);
        }
        Ok(())
    }
}

/// The slug a title makes: lowercase letters and digits, joined by single dashes.
pub fn slug_of(title: &str) -> String {
    let mut slug = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(60);
    slug.trim_matches('-').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_make_slugs_and_deliverables_are_checked() {
        assert_eq!(slug_of("  The Rules screen: v2! "), "the-rules-screen-v2");
        assert_eq!(slug_of("???"), "");
        let ok = Deliverable {
            slug: "a-b".into(),
            title: "A".into(),
            ..Deliverable::default()
        };
        assert_eq!(ok.check(), Ok(()));
        let mut bad = ok.clone();
        bad.slug = "A B".into();
        assert!(matches!(bad.check(), Err(DeliverableError::Slug(_))));
        bad = ok;
        bad.title.clear();
        assert_eq!(bad.check(), Err(DeliverableError::Title));
    }
}
