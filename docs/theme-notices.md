# Notices of the built-in themes

Vyne ships these themes written again from popular open-source ones, with the original
colours. Each is used under its MIT licence, whose text is below; the copyright notice of
each source is given with it, and the same text and notice apply to every theme of that
source. How the licences were read: [theme-licences.md](theme-licences.md). The themes are
selectable by name, with `load-theme` or the `theme-light` and `theme-dark` settings; their
names are those of the originals, which set no terms on them that were found.

Colours an original does not give (the backgrounds of changed lines and merges, and in
some themes a current line, a selection, a border, a quieter text or the comments) are blends of the theme's own colours into
its background. The original files are named below; no code of theirs is shipped.

## Catppuccin

- Themes: `catppuccin-latte`, `catppuccin-frappe`, `catppuccin-macchiato`, `catppuccin-mocha`
- Source: Catppuccin v1.8.0, [`catppuccin/palette`](https://github.com/catppuccin/palette/tree/07d02aa110ef9eb7e7427afca5c73ba9cf7f8ebd) at commit `07d02aa`: `palette.json`, colours and `ansiColors`
- Licence: MIT
- `Copyright (c) 2021 Catppuccin`

## Dracula

- Themes: `dracula`, `alucard`
- Source: Dracula Theme: [`dracula/spec`](https://github.com/dracula/spec/tree/ccf5974d14ec06933332673d34f55aebce28b7d4) at `ccf5974` (`dracula-spec.md`, colours and terminal colours of Dracula); [`dracula/dracula-theme`](https://github.com/dracula/dracula-theme/tree/f7dd2bb6a8a35637a398e8a8a3a0bab5174aa18d) at `f7dd2bb` (readme palette tables, both themes); [`dracula/cursor`](https://github.com/dracula/cursor/tree/21e4edd687bdd5f38e1607c69f19f30cbde22c36) at `21e4edd` (`dev/src/alucard.yml`, terminal colours of Alucard, by Lucas de França and Zeno Rocha). Nothing is taken from the website's specification or from Dracula PRO
- Licence: MIT
- `Copyright (c) 2023 Dracula Theme` (`dracula/dracula-theme`)
- `Copyright (c) 2020 Dracula Theme` (`dracula/spec`)
- `Copyright (c) 2023 Dracula Theme` (`dracula/cursor`)

## Everforest

- Themes: `everforest-dark-hard`, `everforest-light-hard`, `everforest-dark-medium`, `everforest-light-medium`, `everforest-dark-soft`, `everforest-light-soft`
- Source: [`sainnhe/everforest`](https://github.com/sainnhe/everforest/tree/85a86eb62409e3ec88713bff3d1b9d7374e112e4) at commit `85a86eb` (newest tag v0.3.0): `autoload/everforest.vim`, `colors/everforest.vim`
- Licence: MIT
- `Copyright (c) 2019 sainnhe`

## Gruvbox

- Themes: `gruvbox-dark`, `gruvbox-light` (the medium contrast of each)
- Source: [`morhetz/gruvbox`](https://github.com/morhetz/gruvbox/tree/ef8864bb42bf244f0295d1c5a403b27e3d139695) (Vim) at commit `ef8864b`: the palette and terminal colours of `colors/gruvbox.vim`; by Pavel Pertsev
- Licence: MIT, as the repository declares it in its readme ("MIT/X11") and in `package.json`. The repository has no licence file and no copyright line, so none is given here; the owner accepted the declaration on 2026-12-01

- Themes: `kanagawa-wave`, `kanagawa-dragon`, `kanagawa-lotus`
- Source: [`rebelot/kanagawa.nvim`](https://github.com/rebelot/kanagawa.nvim/tree/bb85e4bfc8d89b0e62c8fa53ccdd13d12e2f77b3) at commit `bb85e4b`: `lua/kanagawa/colors.lua`, `lua/kanagawa/themes.lua`
- Licence: MIT
- `Copyright (c) 2021 Tommaso Laurenzi`

## Nord

- Themes: `nord`
- Source: [`nordtheme/nord`](https://github.com/nordtheme/nord/tree/1cef71605416a222e57225b544540ce0fcec18d4) at commit `1cef716` (`src/nord.css`, version 0.2.1); [`nordtheme/alacritty`](https://github.com/nordtheme/alacritty/tree/9949642f3903e8fcb62bfc03f09410e3d78440c2) at `9949642` (`src/nord.yaml`, terminal colours). Dark only
- Licence: MIT
- `Copyright (c) 2016-present Sven Greb <development@svengreb.de> (https://www.svengreb.de)`

## One

- Themes: `one-dark`, `one-light`
- Source: Atom's One Dark and One Light syntax themes, [`atom/atom`](https://github.com/atom/atom/tree/1c3bd35ce238dc0491def9e1780d04748d8e18af/packages) at commit `1c3bd35` (syntax packages 1.8.4): `packages/one-dark-syntax/styles/colors.less`, `packages/one-light-syntax/styles/colors.less`. The originals have no terminal colours: those are made from One's own colours
- Licence: MIT
- `Copyright (c) 2016 GitHub Inc.` (syntax packages)
- `Copyright (c) 2014 GitHub Inc.` (UI packages, no colours taken from them)

## Rosé Pine

- Themes: `rose-pine`, `rose-pine-moon`, `rose-pine-dawn`
- Source: [`rose-pine/rose-pine-palette`](https://github.com/rose-pine/rose-pine-palette/tree/92af52b465ab6e47437aca223c9b8d3009a2023b) at commit `92af52b` (`palette.json`); terminal colours as set by [`rose-pine/neovim`](https://github.com/rose-pine/neovim/tree/ff483051a47e27d84bdef47703538df1ed9f4a47) at `ff48305` (`lua/rose-pine.lua`)
- Licence: MIT
- `Copyright (c) mvllow` (`rose-pine-palette`)
- `Copyright (c) 2023 Rosé Pine` (`rose-pine/neovim` and `rose-pine-theme`)

## Solarized

- Themes: `solarized-dark`, `solarized-light`
- Source: [`altercation/solarized`](https://github.com/altercation/solarized/tree/62f656a02f93c5190a8753159e34b385588d5ff3) at commit `62f656a` (v1.0.0beta2): the colour table of `README.md`
- Licence: MIT
- `Copyright (c) 2011 Ethan Schoonover`

## Tokyo Night

- Themes: `tokyo-night`, `tokyo-night-storm`, `tokyo-night-light`
- Source: Enkia's [`tokyo-night/tokyo-night-vscode-theme`](https://github.com/tokyo-night/tokyo-night-vscode-theme/tree/7c0f11eaef322f293621ca7befe462214b7ea468) 1.1.2 at commit `7c0f11e`: the three files of `themes/`. The Moon and Day styles of the Neovim port (Apache-2.0) are not used
- Licence: MIT
- `Copyright (c) 2018-present Enkia`

## The MIT licence

The text below follows each copyright notice above.

```text
Permission is hereby granted" to the end was identical, once whitespace was
collapsed, in the MIT licence file of every repository in the table below, and of
`catppuccin/catppuccin`, `catppuccin/nvim`, `atom/one-dark-syntax`,
`atom/one-light-syntax`, `joshdick/onedark.vim` and `navarasu/onedark.nvim`. Headings
differ ("MIT License", "The MIT License (MIT)", "MIT License (MIT)" or none). The licences
of the other ports named above were read only as far as the heading and copyright line.
```

## Contrast

The built-in themes keep the original colours, so some are below the 4.5 to 1 that the design asks of text. Faces below it, with their ratio against the theme's background:

| Theme | Below 4.5 |
|---|---|
| catppuccin-latte | muted 4.4, subtle 2.3, comment 2.8, function 4.3, type 2.3, string 3.0, number 2.6, warning 2.3, info 4.3, success 3.0 |
| catppuccin-frappe | subtle 2.9, comment 3.6 |
| catppuccin-macchiato | subtle 3.2, comment 4.1 |
| catppuccin-mocha | subtle 3.4, comment 4.4 |
| dracula | subtle 3.0, comment 3.0 |
| alucard | none |
| everforest-dark-hard | subtle 4.2, comment 4.2 |
| everforest-light-hard | muted 3.2, subtle 2.7, comment 2.7, keyword 3.2, function 2.8, type 2.2, string 2.9, number 3.0, error 3.2, warning 2.2, info 3.3, success 2.8 |
| everforest-dark-medium | subtle 3.8, comment 3.8 |
| everforest-light-medium | muted 3.1, subtle 2.6, comment 2.6, keyword 3.0, function 2.7, type 2.1, string 2.8, number 2.8, error 3.0, warning 2.1, info 3.1, success 2.7 |
| everforest-dark-soft | subtle 3.5, comment 3.5, keyword 4.1, error 4.1 |
| everforest-light-soft | muted 2.8, subtle 2.3, comment 2.3, keyword 2.7, function 2.4, type 1.9, string 2.5, number 2.6, error 2.7, warning 1.9, info 2.8, success 2.4 |
| gruvbox-dark | subtle 4.0, keyword 4.3, comment 4.0, error 4.3 |
| gruvbox-light | muted 4.3, subtle 3.2, function 4.3, type 3.3, string 4.3, comment 3.2, warning 3.3, success 4.3 |
| kanagawa-wave | subtle 2.2, comment 3.3, error 3.7, info 4.2 |
| kanagawa-dragon | subtle 2.8, comment 4.2, error 4.0 |
| kanagawa-lotus | subtle 2.2, comment 2.9, type 3.9, string 3.3, number 3.7, error 3.7, warning 2.2, info 4.0, success 3.3 |
| nord | subtle 1.7, comment 2.8, number 4.4, error 3.1 |
| one-dark | muted 4.0, subtle 2.3, comment 2.3, error 4.4 |
| one-light | subtle 2.5, comment 2.5, function 3.9, type 3.3, string 3.1, number 3.9, error 3.5, warning 3.3, info 3.9, success 3.1 |
| rose-pine | subtle 3.4, comment 3.4, keyword 3.4, success 3.4 |
| rose-pine-moon | subtle 3.0, comment 3.0, keyword 4.3, success 4.3 |
| rose-pine-dawn | muted 4.0, subtle 2.7, comment 2.7, function 2.6, type 3.1, string 2.1, number 2.6, error 3.8, warning 2.1, info 3.1 |
| solarized-dark | subtle 2.8, comment 2.8, function 4.1, number 3.3, error 3.2, info 4.1 |
| solarized-light | text 4.1, muted 2.5, subtle 2.5, comment 2.5, keyword 3.0, function 3.4, type 3.0, string 2.9, number 4.2, error 4.3, warning 3.0, info 3.4, success 3.0 |
| tokyo-night | muted 4.2, subtle 1.6, comment 2.5, error 4.2 |
| tokyo-night-storm | muted 4.3, subtle 1.5, comment 2.7, error 3.6 |
| tokyo-night-light | muted 3.9, subtle 2.1, comment 2.8, error 4.3 |
