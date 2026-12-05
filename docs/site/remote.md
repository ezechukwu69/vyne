# Files on other machines

Open a file on another machine by writing the machine in its name, in `C-x C-f` or
wherever a file name is asked for:

```
/ssh:host:/etc/hosts
/ssh:you@host#2222:~/notes.md
/tailscale:you@box.tail1234.ts.net:/srv/app
```

The form is `/method:[user@]host[#port]:path`. A path that does not begin with `/` is
taken from your home directory there. In a file prompt, type `/ssh:` after the directory
it starts with and the input starts again from there.

Nothing needs to be installed on the other machine but a POSIX shell and the usual tools.

## Completing names

In the file prompt, `/` also offers the hosts of `~/.ssh/config` as `ssh:host:/`, the
machines of your tailnet as `tailscale:host:/`, and `github:you/` for the account `gh` is
logged in to. After `/github:owner/` or `/gitlab:group/` the repositories there are listed.
User names are not completed: add `user@` yourself where a machine needs one. Other `gh`
hosts, your GitLab account and methods added from Scheme are typed by hand.

## Connecting

Vyne runs your system's `ssh`, so your `~/.ssh/config` applies: aliases, keys, your agent,
jump hosts (`ProxyJump`) and shared connections. If your configuration shares no
connection for a host, Vyne shares one of its own, kept for ten minutes after its last use.
A password, a passphrase or the question about an unknown host key is asked in the editor.
Vyne stores no password and never turns a host key check off.

`/tailscale:` uses `tailscale ssh`, and needs Tailscale SSH to be on at the other machine.

Reading and saving happen on threads of their own, and are given up after a while, so a
machine that does not answer does not stop you typing.

## Saving

A new file is written beside the old one, checked to be whole and then renamed over it, so
losing the connection part way leaves the old file as it was and your buffer unsaved.
Permissions are kept. A file with other hard links, or owned by somebody else, is written
where it is. If the file changed over there since you read it, you are asked first, as for
a local file.

The copies Vyne keeps of unsaved text stay on your own machine, readable by you alone.

## What runs over there

From a buffer or a directory listing on another machine:

- The [directory editor](dired.md) lists, renames, copies and deletes there. Files cannot
  be copied or moved between machines in it.
- [Compiling](processes.md) and other commands run there, in that directory, by your shell
  there. File names in their output are files there.
- [Searching a project](project-search.md) uses `grep` there.
- [Version control](vc.md) runs Git there: status, differences, history, staging and
  committing. Git there uses its own keys and helpers, and asks you nothing.
- A [terminal](terminal.md) is a shell there.

A command run there uses the connection that opening a file made. If it has closed, open
or save a file on that machine to connect again.

## GitHub and GitLab, without cloning

```
/github:owner/repo:/src/main.rs
/github:v1.2@owner/repo:/
/gitlab:group/subgroup/project:/README.md
```

To read from a host other than the one `gh` or `glab` uses by default, write it first,
as in `/gitlab:gitlab.com/group/project:/`. A branch, tag or commit goes before the repository, with `@`. These are read through the
host's API by your `gh` or `glab`, with the login you gave them; nothing is cloned and no
shell is used. Files and directories can be opened and listed. Nothing can be saved,
changed, run or searched there: clone the repository for that.

## Other ways to reach files

A package or your configuration can add a method: a command line that is given a shell
script as its last argument.

```scheme
(add-remote-method! "sudo" (list "sudo" "-n" "-u" "{user}" "sh" "-c"))
(add-remote-method! "docker" (list "docker" "exec" "-i" "{host}" "sh" "-c"))
```

Then `/sudo:root@localhost:/etc/hosts` and `/docker:web:/app` are file names.

## What is not done there

The other machine is not trusted: nothing in a name or a file from it runs on yours.
So these do not work for its files:

- Language servers, `.editorconfig`, pictures, and the marks of Git beside lines and in
  listings.
- Noticing by itself that a directory or a file changed: press `g`, or revert.
- Jujutsu, and the version control commands that read the repository's own files, such as
  the state of a merge or a rebase.
- A project search does not read `.gitignore`, and a regular expression is first narrowed
  by that machine's `grep`.
