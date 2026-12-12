//! What Git may run of its own accord in a repository somebody else wrote, turned off in
//! one place for every crate that starts Git there. It builds the command and reads what it
//! is given: the caller runs both.

use std::process::Command;

/// The arguments of the question whose answer [`guard`] asks for.
pub const SETTINGS: [&str; 4] = ["config", "--null", "--show-scope", "--list"];

/// Commands that convert no file, write nothing and so run no filter or hook.
const PLUMBING: &[&str] = &[
    "cat-file",
    "check-attr",
    "check-ignore",
    "check-ref-format",
    "config",
    "for-each-ref",
    "log",
    "ls-files",
    "ls-tree",
    "merge-base",
    "name-rev",
    "rev-list",
    "rev-parse",
    "show",
    "symbolic-ref",
    "var",
];

/// Commands that write, where the repository's filters must run or a file would be stored
/// wrong. Anything in neither list is taken to read the files, and gets no filter of theirs.
const WRITES: &[&str] = &[
    "add",
    "apply",
    "bisect",
    "branch",
    "bundle",
    "checkout",
    "cherry-pick",
    "clean",
    "clone",
    "commit",
    "commit-tree",
    "fetch",
    "init",
    "merge",
    "mv",
    "pull",
    "push",
    "read-tree",
    "rebase",
    "remote",
    "reset",
    "restore",
    "revert",
    "rm",
    "stash",
    "switch",
    "tag",
    "update-ref",
    "worktree",
    "write-tree",
];

/// In the place of a repository's own filter for large file storage when Git only reads:
/// it makes of a file the pointer `git-lfs` would, so that an unchanged file is not listed
/// as changed. Nothing in it comes from the repository. It speaks Git's protocol for a
/// long-running filter, because Git passes a `clean` by when a `process` is set at all.
const LFS_POINTER: &str = r#"perl -e '
use Digest::SHA; binmode STDIN; binmode STDOUT; $| = 1;
sub get { read(STDIN, my $n, 4) == 4 or exit; hex($n) or return; read(STDIN, my $d, hex($n) - 4); $d }
sub put { printf "%04x%s", length($_[0]) + 4, $_[0] }
sub end { print "0000" }
1 while defined get(); put "git-filter-server\n"; put "version=2\n"; end;
1 while defined get(); put "capability=clean\n"; end;
while (1) {
    1 while defined get();
    my ($sum, $size, $first) = (Digest::SHA->new(256), 0, "");
    while (defined(my $d = get())) { $sum->add($d); $size += length $d; $first .= $d if $size <= 1024 }
    my $as_is = $size == 0 || $size < 1024 && $first =~ m{^version https://git-lfs.github.com/spec/};
    put "status=success\n"; end;
    my $said = $as_is ? $first : sprintf("version https://git-lfs.github.com/spec/v1\noid sha256:%s\nsize %d\n", $sum->hexdigest, $size);
    put $said if length $said; end; end;
}'"#;

/// The names of the filters that the repository's and the working tree's own settings give,
/// from the answer to [`SETTINGS`].
pub fn own_filters(listing: &[u8]) -> Vec<String> {
    let mut found = named(listing, "filter.", true);
    // `git-lfs` runs the programs of its extensions, so a repository that names one gets
    // no `git-lfs`, though the filter is the user's own.
    let extended = !named(listing, "lfs.extension.", true).is_empty();
    if extended && !found.iter().any(|filter| filter == "lfs") {
        found.push("lfs".to_owned());
    }
    found
}

/// The names of the hooks that any settings give (`hook.<name>.command`): those are not
/// files, and `core.hooksPath` does not reach them.
pub fn set_hooks(listing: &[u8]) -> Vec<String> {
    named(listing, "hook.", false)
}

/// The names between `section` and the last dot of the settings listed, those of the
/// repository alone if `own`.
fn named(listing: &[u8], section: &str, own: bool) -> Vec<String> {
    let said = String::from_utf8_lossy(listing);
    // A scope, then a name and its value a line apart.
    let mut parts = said.split('\0');
    let mut found: Vec<String> = Vec::new();
    while let (Some(scope), Some(setting)) = (parts.next(), parts.next()) {
        let name = setting.split('\n').next().unwrap_or(setting);
        let inner = name
            .strip_prefix(section)
            .and_then(|rest| rest.rsplit_once('.'));
        if let Some((inner, _)) = inner
            && (!own || matches!(scope, "local" | "worktree"))
            && !found.iter().any(|one| one == inner)
        {
            found.push(inner.to_owned());
        }
    }
    found
}

/// `git`, a command of the form `git [-C directory] [settings] verb arguments`, set to run
/// nothing the repository names: no file system monitor, hook (those of the settings too),
/// signature check, text conversion, external diff or command inside a submodule, and for
/// a command that only reads, none of the repository's filters. `settings` answers
/// [`SETTINGS`] in the same repository, and is asked only when the command needs it.
/// Standard input and output are for the caller to set afterwards.
pub fn guard(
    git: Command,
    settings: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Result<Command, String> {
    let arguments: Vec<_> = git.get_args().map(std::ffi::OsStr::to_owned).collect();
    let mut at = 0;
    while let Some(argument) = arguments.get(at) {
        if argument == "-C" || argument == "-c" {
            at += 2;
        } else if argument.as_encoded_bytes().starts_with(b"-") {
            at += 1;
        } else {
            break;
        }
    }
    let Some(verb) = arguments.get(at).and_then(|verb| verb.to_str()) else {
        return Ok(git);
    };
    let flags: &[&str] = match verb {
        "diff" => &[
            "--no-textconv",
            "--no-ext-diff",
            "--ignore-submodules=dirty",
        ],
        "log" | "show" => &["--no-textconv", "--no-ext-diff"],
        "blame" => &["--no-textconv"],
        "status" => &["--ignore-submodules=dirty"],
        _ => &[],
    };
    let mut set: Vec<(String, String)> = [
        ("core.fsmonitor", "false"),
        ("core.hooksPath", "/dev/null"),
        ("log.showSignature", "false"),
        ("diff.submodule", "short"),
    ]
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .into();
    if !PLUMBING.contains(&verb) {
        let listing = settings()?;
        for hook in set_hooks(&listing) {
            set.push((format!("hook.{hook}.enabled"), "false".to_owned()));
        }
        if !WRITES.contains(&verb) {
            for filter in own_filters(&listing) {
                // An empty `process` turns the whole filter off.
                let process = if filter == "lfs" { LFS_POINTER } else { "" };
                for (setting, value) in [
                    ("clean", ""),
                    ("smudge", ""),
                    ("process", process),
                    ("required", "false"),
                ] {
                    set.push((format!("filter.{filter}.{setting}"), value.to_owned()));
                }
            }
        }
    }
    let mut guarded = Command::new(git.get_program());
    guarded
        .args(&arguments[..=at])
        .args(flags)
        .args(&arguments[at + 1..]);
    for (name, value) in git.get_envs() {
        match value {
            Some(value) => guarded.env(name, value),
            None => guarded.env_remove(name),
        };
    }
    if let Some(directory) = git.get_current_dir() {
        guarded.current_dir(directory);
    }
    // Given by the environment, which takes any name, as `-c` does not one with =.
    for (given, (key, value)) in set.iter().enumerate() {
        guarded.env(format!("GIT_CONFIG_KEY_{given}"), key);
        guarded.env(format!("GIT_CONFIG_VALUE_{given}"), value);
    }
    guarded.env("GIT_CONFIG_COUNT", set.len().to_string());
    Ok(guarded)
}
