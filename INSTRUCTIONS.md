# Vyne

Vyne is a emacs based text editor written in [GPUI](https://gpui.rs/)

# Project plan

Implementing a text editor with buffers and windows, directory editor similar to dired
The primary interface between the user and the editor is a vertical completion interface similar to Emacs Vertico.
The editor should be configurable in scheme, every action within the editor should be a lisp function using the state machine approach,
with a client-server approach with multi threading support

# List of features

- [ ] LSP, with default configs for known programming languages with option to ship extra options
- [ ] TreeSitter
- [ ] package manager, which pulls for source control
- [ ] compilation mode
- [ ] minor and major modes with keybinding attachment on those modes
- [ ] Have an option for evil, emacs, helix keybinds
- [ ] Git and JJ support, with staging, worktrees, branching, checkout, committing etc. Similar to magit with pretty diffs support
- [ ] Merge editor as part of the Git feature, for resolving conflicts
- [ ] Forge integration like Magit Forge, and code review: pulling, issues, pull requests, comments, code suggestions and so on
- [ ] Transient menus, like Emacs transient, as a built-in user interface
- [ ] Add embedded browser support, image viewing support
- [ ] A built-in terminal, using Ghostty's terminal library or Rex
- [ ] Editing files on other machines over SSH, like Emacs TRAMP
- [ ] Org mode features
- [ ] external commands and AI agents being able to run commands on the server
- [ ] Font configuration
- [ ] Configuration of the entire UI
- [ ] Theming: users can theme the editor, with options to import Neovim, Zed and Emacs themes
- [ ] Features and modes are written in Lisp (Scheme) rather than Rust wherever possible: the core is the editor and rendering, Scheme does the logic and lays out the UI, and Rust provides helpers that Scheme calls
- [ ] Plugins can create their own UI elements, similar to VS Code, drawn natively without a webview
- [ ] Linting
- [ ] Formatting
- [ ] Debugging
- [ ] Command menu, similar to Vertico and Marginalia, that lists every callable function marked as interactive (like Emacs `(interactive)`)
- [ ] Project search and replace, similar to `consult-grep`, with export to an editable results buffer like Emacs grep edit mode
- [ ] Incremental search in a buffer with `C-s` and `C-r`
- [ ] Imenu for code symbols, shown in the Vertico-like command menu
- [ ] Eldoc-like documentation buffer and a message area
- [ ] `C-h` help to inspect all functions the editor has
- [ ] Every function made in Scheme has an example usage that help shows, and help is previewable from its menu
- [ ] Status line and tab line
- [ ] Workspaces
- [ ] Rules for where specific buffers open, configured in Scheme
- [ ] Project management, similar to `project.el`
- [ ] A design scheme for the editor, following the design provided for its look and feel
      ([values](docs/design/design-scheme.md))
- [ ] Scheme definitions are shared: what one thread defines or changes, the others see
- [ ] Text stored in a rope, similar to the Zed editor
- [x] Open source under the AGPL, version 3 or later, a licence GitHub recognises

# Documentation

Every added feature comes with:

- A documentation web page for users, written so it can be hosted on GitHub Pages later
- A reference entry for each Lisp (Scheme) function saying what it does, grouped by
  category (LSP, UI, fonts and so on)
- A Markdown file explaining its architecture and how to maintain it, for collaborators
