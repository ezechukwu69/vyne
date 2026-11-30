//! The icons that say what kind of thing a candidate is. They are drawn for Vyne, so
//! there is no icon font to install and no licence to carry. A client with no icons
//! loses nothing else.

/// Declares each icon with the path it is loaded by, the face it is coloured with
/// and its drawing: strokes on a grid of 16, tinted by whoever draws it.
macro_rules! icons {
    ($($icon:ident => $path:literal, $face:literal, $drawing:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon {
            $($icon,)*
        }

        impl Icon {
            pub const ALL: &[Icon] = &[$(Icon::$icon,)*];

            pub fn path(self) -> &'static str {
                match self {
                    $(Icon::$icon => concat!("icons/", $path, ".svg"),)*
                }
            }

            pub fn face(self) -> &'static str {
                match self {
                    $(Icon::$icon => $face,)*
                }
            }

            pub fn svg(self) -> &'static str {
                match self {
                    $(Icon::$icon => concat!(
                        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round">"##,
                        $drawing,
                        "</svg>"
                    ),)*
                }
            }
        }
    };
}

icons! {
    Command => "command", "function",
        r#"<path d="M8 1.6 13.8 4.4v7.2L8 14.4 2.2 11.6V4.4z"/><path d="M4.9 5.9 8 7.4l3.1-1.5M8 7.4v3.8"/>"#;
    Directory => "directory", "warning",
        r#"<path d="M1.8 4.2c0-.6.4-1 1-1h3.4l1.5 1.7h5.5c.6 0 1 .4 1 1v6c0 .6-.4 1-1 1H2.8c-.6 0-1-.4-1-1z"/>"#;
    File => "file", "muted",
        r#"<path d="M4 1.8h5l3.4 3.4v8.2c0 .5-.3.8-.8.8H4c-.5 0-.8-.3-.8-.8V2.6c0-.5.3-.8.8-.8z"/><path d="M8.8 2v3.5h3.4"/>"#;
    Code => "code", "keyword",
        r#"<path d="M5.4 4.4 1.8 8l3.6 3.6M10.6 4.4 14.2 8l-3.6 3.6M9.2 3 6.8 13"/>"#;
    Text => "text", "info",
        r#"<path d="M4 1.8h5l3.4 3.4v8.2c0 .5-.3.8-.8.8H4c-.5 0-.8-.3-.8-.8V2.6c0-.5.3-.8.8-.8z"/><path d="M5.6 7.2h4.8M5.6 9.4h4.8M5.6 11.6h3"/>"#;
    Config => "config", "type",
        r#"<path d="M2 4.5h6.2M11.8 4.5H14M2 11.5h2.2M7.8 11.5H14"/><circle cx="10" cy="4.5" r="1.8"/><circle cx="6" cy="11.5" r="1.8"/>"#;
    Image => "image", "string",
        r#"<rect x="1.8" y="2.8" width="12.4" height="10.4" rx="1.2"/><circle cx="5.4" cy="6.2" r="1.1"/><path d="m2.4 12 3.8-3.6 2.8 2.5 2-1.7 2.8 2.6"/>"#;
    Buffer => "buffer", "success",
        r#"<rect x="1.8" y="2.6" width="12.4" height="10.8" rx="1.4"/><path d="M1.8 5.8h12.4M4.4 8.4h5.2M4.4 10.8h3.2"/>"#;
    Fix => "fix", "warning",
        r#"<path d="M5.7 10.6C4.5 9.8 3.8 8.5 3.8 7a4.2 4.2 0 0 1 8.4 0c0 1.5-.7 2.8-1.9 3.6v1.3H5.7z"/><path d="M6.2 14.3h3.6"/>"#;
    Refactor => "refactor", "keyword",
        r#"<path d="M2.4 5.2h10.8M10.6 2.6l2.6 2.6-2.6 2.6M13.6 10.8H2.8M5.4 8.2l-2.6 2.6 2.6 2.6"/>"#;
    Other => "other", "subtle",
        r#"<circle cx="8" cy="8" r="2.4"/>"#;
}

impl Icon {
    /// The icon for a candidate of this kind and name. A file's is chosen by what
    /// its name ends in.
    pub fn of(kind: &str, name: &str) -> Self {
        match kind {
            "command" => Icon::Command,
            "directory" => Icon::Directory,
            "buffer" => Icon::Buffer,
            // What a language server offers to do.
            "fix" => Icon::Fix,
            "refactor" => Icon::Refactor,
            "source" => Icon::Config,
            "file" => Self::of_file(name),
            _ => Icon::Other,
        }
    }

    fn of_file(name: &str) -> Self {
        let end = name.rsplit_once('.').map_or("", |(_, end)| end);
        match end.to_ascii_lowercase().as_str() {
            "rs" | "scm" | "ss" | "el" | "lisp" | "clj" | "py" | "js" | "jsx" | "ts" | "tsx"
            | "go" | "c" | "h" | "cc" | "cpp" | "hpp" | "java" | "kt" | "swift" | "rb" | "php"
            | "lua" | "sh" | "zsh" | "bash" | "zig" | "hs" | "ml" | "ex" | "exs" | "html"
            | "css" | "scss" | "vue" | "svelte" | "sql" => Icon::Code,
            "md" | "markdown" | "txt" | "org" | "rst" | "adoc" | "log" => Icon::Text,
            "toml" | "json" | "yaml" | "yml" | "ini" | "conf" | "cfg" | "lock" | "xml" => {
                Icon::Config
            }
            "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "bmp" | "ico" => Icon::Image,
            _ => Icon::File,
        }
    }

    /// The drawing of the icon loaded by this path.
    pub fn load(path: &str) -> Option<&'static str> {
        let found = Self::ALL.iter().find(|icon| icon.path() == path);
        found.map(|icon| icon.svg())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_candidate_has_the_icon_of_its_kind_and_a_file_of_its_name() {
        assert_eq!(Icon::of("command", "x.rs"), Icon::Command);
        assert_eq!(Icon::of("directory", "src/"), Icon::Directory);
        assert_eq!(Icon::of("file", "main.RS"), Icon::Code);
        assert_eq!(Icon::of("file", "Cargo.toml"), Icon::Config);
        assert_eq!(Icon::of("file", "LICENSE"), Icon::File);
        assert_eq!(Icon::of("fix", "y"), Icon::Fix);
        assert_eq!(Icon::of("", "y"), Icon::Other);
        for icon in Icon::ALL {
            assert_eq!(Icon::load(icon.path()), Some(icon.svg()));
        }
    }
}
