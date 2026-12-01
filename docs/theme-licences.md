# Licences of the candidate built-in themes

Checked on 2026-12-01 for [M14](../PLAN.md#m14--fonts-and-ui-configuration). Every
licence was read in the theme's own repository at the commit named below, over public
pages. This is a reading of the files, not legal advice.

The plan's criteria: a licence compatible with AGPL-3.0-or-later (such as MIT, BSD, ISC,
Apache-2.0, GPL-3.0 or CC0); none with no licence, a proprietary one, a limit on use, or
GPL-2.0 only. Each theme ships with its authors, source, version and licence text, and
keeps its name only where its terms allow. A missing or unclear licence is never
"allowed".

## Summary

| Theme | Original | Licence | Light | Terminal colours in a licensed file | Verdict |
|---|---|---|---|---|---|
| [Catppuccin](#catppuccin) | `catppuccin/palette` | MIT | Yes (Latte) | Yes | **Allowed** |
| [Dracula](#dracula) | `dracula/dracula-theme` | MIT | Yes (Alucard) | Yes, in two other Dracula repositories | **Allowed**, from the files named only |
| [Everforest](#everforest) | `sainnhe/everforest` | MIT | Yes | Yes | **Allowed** |
| [Gruvbox](#gruvbox) | `morhetz/gruvbox` | Declared "MIT", no licence text | Yes | Yes, under the same declaration | **Allowed**: the owner accepted the declaration (2026-12-01) |
| [Kanagawa](#kanagawa) | `rebelot/kanagawa.nvim` | MIT | Yes (Lotus) | Yes | **Allowed** |
| [Nord](#nord) | `nordtheme/nord` | MIT | No official light theme found | Yes, in an official port | **Allowed** |
| [One](#one) | `atom/atom` (One Dark, One Light) | MIT | Yes | **No**, only in third-party ports | **Allowed**; terminal colours open |
| [Rosé Pine](#rosé-pine) | `rose-pine/rose-pine-palette` | MIT | Yes (Dawn) | Yes, in the official Neovim port | **Allowed** |
| [Solarized](#solarized) | `altercation/solarized` | MIT | Yes | Yes | **Allowed** |
| [Tokyo Night](#tokyo-night) | `enkia/tokyo-night-vscode-theme` (moved) | MIT | Yes | Yes | **Allowed** |

"Allowed" means the licence passes, on condition that the
[copyright lines and licence text](#notices) ship in the file of notices. No naming terms
were found for any theme (see the first question below).

## Questions for the owner

1. **Names.** No licence file, readme or project page that was checked sets any term on a
   theme's name, either way. That is silence, not permission, and no trademark register was
   searched. Is silence enough to keep the original names? (The MIT text does not mention
   names or trademarks.)
2. **Gruvbox.** Accept the declaration without a licence text, ask the author for one, or
   leave it out? Details [below](#gruvbox).
3. **One's terminal colours.** The original theme packages define none. Take them from a
   port (an extra notice), or derive them from One's own palette?
4. **Nord's light theme.** Ship dark only? No official light theme was found, though the
   project's documentation says how to use the colours in bright designs.
5. **Tokyo Night's styles.** The original's Night, Storm and Light, or also the Moon and
   Day styles of the Neovim port, which would bring in Apache-2.0?

## Themes

### Catppuccin

- **Original:** [`catppuccin/palette`](https://github.com/catppuccin/palette/tree/07d02aa110ef9eb7e7427afca5c73ba9cf7f8ebd),
  the palette repository of the Catppuccin organisation. Also read:
  [`catppuccin/catppuccin`](https://github.com/catppuccin/catppuccin/tree/d09787dd98ca6fba08af5ef2ae94a7e09f17daca)
  (the project) and the official
  [`catppuccin/nvim`](https://github.com/catppuccin/nvim/tree/edefef779ab08ce1a4a404713e3012b0d202bd35).
- **Version:** v1.8.0, commit `07d02aa` (2026-03-21).
- **Licence:** MIT in all three
  ([palette](https://github.com/catppuccin/palette/blob/07d02aa110ef9eb7e7427afca5c73ba9cf7f8ebd/LICENSE),
  [project](https://github.com/catppuccin/catppuccin/blob/d09787dd98ca6fba08af5ef2ae94a7e09f17daca/LICENSE),
  [nvim](https://github.com/catppuccin/nvim/blob/edefef779ab08ce1a4a404713e3012b0d202bd35/LICENSE.md)).
- **Authors:** "Catppuccin" in the licence, "Catppuccin Org" in the readme. No individual
  holder is named.
- **Naming and branding:** none found in the readmes or on the
  [licensing page](https://catppuccin.com/licensing); the
  [style guide](https://github.com/catppuccin/catppuccin/blob/d09787dd98ca6fba08af5ef2ae94a7e09f17daca/docs/style-guide.md)
  was searched for terms on names, not read in full.
- **Variants:** Latte (light); Frappé, Macchiato and Mocha (dark).
- **Palette:** [`palette.json`](https://github.com/catppuccin/palette/blob/07d02aa110ef9eb7e7427afca5c73ba9cf7f8ebd/palette.json);
  terminal colours under `ansiColors` in each flavour, normal and bright.
- **Verdict: allowed.** MIT.

### Dracula

- **Original:** [`dracula/dracula-theme`](https://github.com/dracula/dracula-theme/tree/f7dd2bb6a8a35637a398e8a8a3a0bab5174aa18d);
  ports for single applications have their own repositories in the same organisation.
- **Version:** commit `f7dd2bb` (2026-12-01), later than tag v1.2.5.
- **Licence:** MIT ([LICENSE](https://github.com/dracula/dracula-theme/blob/f7dd2bb6a8a35637a398e8a8a3a0bab5174aa18d/LICENSE)).
- **Authors:** "Dracula Theme". The readme says Zeno Rocha created it and Lucas de França
  joined as co-maintainer.
- **Variants and where they are defined (all in MIT repositories):**
  - Dracula (dark) and Alucard (light): the "Color Palette (OSS)" tables of the
    [readme](https://github.com/dracula/dracula-theme/blob/f7dd2bb6a8a35637a398e8a8a3a0bab5174aa18d/README.md).
  - Dark terminal colours:
    [`dracula/spec` `dracula-spec.md`](https://github.com/dracula/spec/blob/ccf5974d14ec06933332673d34f55aebce28b7d4/dracula-spec.md)
    (2022-07-21, "ANSI" section;
    [LICENSE](https://github.com/dracula/spec/blob/ccf5974d14ec06933332673d34f55aebce28b7d4/LICENSE)).
    All 16 equal the current website's.
  - Light terminal colours:
    [`dracula/cursor` `dev/src/alucard.yml`](https://github.com/dracula/cursor/blob/21e4edd687bdd5f38e1607c69f19f30cbde22c36/dev/src/alucard.yml)
    ([LICENSE](https://github.com/dracula/cursor/blob/21e4edd687bdd5f38e1607c69f19f30cbde22c36/LICENSE)),
    which names Lucas de França and Zeno Rocha as authors. All 16 equal the website's.
- **Do not take from:**
  - The website specification at <https://draculatheme.com/spec>, from
    [`dracula/draculatheme.com`](https://github.com/dracula/draculatheme.com/tree/00ee86fe46294646e7b17137c4982b6a835b3e18):
    unclear. Its readme says MIT and links `./LICENSE`, which was not there (also tried
    `LICENSE.md`, `license`, `LICENSE.txt`), and GitHub detects no licence.
  - **Dracula PRO**, a paid product with a licence for a limited number of devices,
    including its own version of Alucard.
- **For whoever writes the theme:** the readme and the website specification give
  different colours for the dark theme's "Current Line". For editors that cannot blend a
  translucent line colour, the specification suggests separate solid ones.
- **Naming and branding:** none found in the readmes, `/about` or `/pro`. The
  `/contribute` page yielded no matching text, so treat it as **not checked**; `/terms`,
  `/trademark`, `/brand` and `/license` do not exist.
- **Verdict: allowed**, from the MIT files above only.

### Everforest

- **Original:** [`sainnhe/everforest`](https://github.com/sainnhe/everforest/tree/85a86eb62409e3ec88713bff3d1b9d7374e112e4) (Vim).
- **Version:** commit `85a86eb` (2026-06-08); the newest tag is v0.3.0.
- **Licence:** MIT ([LICENSE](https://github.com/sainnhe/everforest/blob/85a86eb62409e3ec88713bff3d1b9d7374e112e4/LICENSE)),
  named again in the source file headers.
- **Authors:** sainnhe (Sainnhe Park); the readme lists Jef LeCompte as a second
  maintainer.
- **Naming and branding:** none found.
- **Variants:** dark and light, each in hard, medium and soft.
- **Palette:** `everforest#get_palette` from line 40 of
  [`autoload/everforest.vim`](https://github.com/sainnhe/everforest/blob/85a86eb62409e3ec88713bff3d1b9d7374e112e4/autoload/everforest.vim),
  described in [`palette.md`](https://github.com/sainnhe/everforest/blob/85a86eb62409e3ec88713bff3d1b9d7374e112e4/palette.md);
  terminal colours around lines 537–568 of
  [`colors/everforest.vim`](https://github.com/sainnhe/everforest/blob/85a86eb62409e3ec88713bff3d1b9d7374e112e4/colors/everforest.vim).
- **Verdict: allowed.** MIT.

### Gruvbox

- **Original:** [`morhetz/gruvbox`](https://github.com/morhetz/gruvbox/tree/ef8864bb42bf244f0295d1c5a403b27e3d139695) (Vim), by Pavel Pertsev.
- **Version:** commit `ef8864b` (2026-09-18); tags include v2.0.0 and v3.0.1-rc.0.
- **What the repository says about its licence:**
  - The [readme](https://github.com/morhetz/gruvbox/blob/ef8864bb42bf244f0295d1c5a403b27e3d139695/README.md)
    ends with a "License" heading and "MIT/X11", linking to the Wikipedia article.
  - [`package.json`](https://github.com/morhetz/gruvbox/blob/ef8864bb42bf244f0295d1c5a403b27e3d139695/package.json)
    has `"license": "MIT"` and names Pavel Pertsev as author.
- **What it lacks:** no `LICENSE`, `LICENSE.md`, `LICENSE.txt` or `COPYING` at the commit
  read or at either tag; no licence text; no copyright line in any text file at that
  commit. GitHub detects no licence.
- **Requests to add one:** pull request
  [morhetz/gruvbox#252](https://github.com/morhetz/gruvbox/pull/252) (2018) is open with
  no comments; [morhetz/gruvbox#410](https://github.com/morhetz/gruvbox/pull/410) was
  closed unmerged in 2022. Who closed it was **not verified**.
- **Other repositories with a licence file, none of which settles the original:**
  - [`gruvbox-community/gruvbox`](https://github.com/gruvbox-community/gruvbox/blob/180ad85971343df68be3422a5630fa84e45a9ab2/LICENSE.md),
    a community copy, has an MIT file naming Pavel Pertsev. The file's history shows a
    2018-08-21 commit by `dijonkitchen`, who also opened #252: a third party's text.
  - [`sainnhe/gruvbox-material`](https://github.com/sainnhe/gruvbox-material/tree/11d779b26a9ab2b3db8c22c6ac9fb6e8ed4fea79)
    (MIT, 2020 sainnhe) and
    [`ellisonleao/gruvbox.nvim`](https://github.com/ellisonleao/gruvbox.nvim/tree/48262cda6a8a921b159c8ec3e21b48ccd870b7b2)
    (MIT, 2021 NpX) are other people's versions. How far their colours match the
    original, and what they took from it, was not examined.
- **Naming and branding:** none found.
- **Variants:** dark and light, with contrast options.
- **Palette:** from line 90 of
  [`colors/gruvbox.vim`](https://github.com/morhetz/gruvbox/blob/ef8864bb42bf244f0295d1c5a403b27e3d139695/colors/gruvbox.vim);
  terminal colours around lines 275–297.
- **Verdict: allowed, by the owner's decision of 2026-12-01 to accept the declaration.** MIT is declared twice, so this is not a
  repository that is silent on its licence, but it gives no licence text and no copyright
  line to ship, which the plan requires. Options:
  1. Accept the declaration and put the standard MIT text in the notices, saying that
     upstream states "MIT" without a text or copyright line.
  2. Ask the author for a licence file first (neither earlier request has been merged).
  3. Leave Gruvbox out.

### Kanagawa

- **Original:** [`rebelot/kanagawa.nvim`](https://github.com/rebelot/kanagawa.nvim/tree/bb85e4bfc8d89b0e62c8fa53ccdd13d12e2f77b3) (Neovim).
- **Version:** commit `bb85e4b` (2026-05-10); no tags were listed.
- **Licence:** MIT ([LICENSE](https://github.com/rebelot/kanagawa.nvim/blob/bb85e4bfc8d89b0e62c8fa53ccdd13d12e2f77b3/LICENSE)).
- **Authors:** Tommaso Laurenzi.
- **Naming and branding:** none found. The readme says the colours were inspired by a
  painting by Katsushika Hokusai.
- **Variants:** Wave and Dragon (dark), Lotus (light).
- **Palette:** [`lua/kanagawa/colors.lua`](https://github.com/rebelot/kanagawa.nvim/blob/bb85e4bfc8d89b0e62c8fa53ccdd13d12e2f77b3/lua/kanagawa/colors.lua);
  roles and terminal colours (`term` tables at lines 174, 277 and 379) in
  [`lua/kanagawa/themes.lua`](https://github.com/rebelot/kanagawa.nvim/blob/bb85e4bfc8d89b0e62c8fa53ccdd13d12e2f77b3/lua/kanagawa/themes.lua).
- **Verdict: allowed.** MIT. (`lua/kanagawa/lib/hsluv.lua` carries a third party's
  MIT-style notice; a theme written again does not need it.)

### Nord

- **Original:** [`nordtheme/nord`](https://github.com/nordtheme/nord/tree/1cef71605416a222e57225b544540ce0fcec18d4)
  (`arcticicestudio/nord` resolves to the same commit).
- **Version:** commit `1cef716` (2023-05-03) on `develop`. `package.json` says 0.2.1; the
  newest tag is v0.2.0.
- **Licence:** MIT ([license](https://github.com/nordtheme/nord/blob/1cef71605416a222e57225b544540ce0fcec18d4/license)).
- **Authors:** Sven Greb. The website footer also names Arctic Ice Studio.
- **Naming and branding:** none found in the readme or on the colours page; `/brand`,
  `/trademark` and `/docs/branding` do not exist on nordtheme.com.
- **Variants:** dark. The readme and the
  [colours page](https://www.nordtheme.com/docs/colors-and-palettes) say how the palette
  serves "dark & bright ambiance designs", but no official light theme was found. The
  list of official ports was not searched exhaustively.
- **Palette:** [`src/nord.css`](https://github.com/nordtheme/nord/blob/1cef71605416a222e57225b544540ce0fcec18d4/src/nord.css)
  (16 colours). Terminal colours:
  [`nordtheme/alacritty` `src/nord.yaml`](https://github.com/nordtheme/alacritty/blob/9949642f3903e8fcb62bfc03f09410e3d78440c2/src/nord.yaml)
  ([license](https://github.com/nordtheme/alacritty/blob/9949642f3903e8fcb62bfc03f09410e3d78440c2/license):
  MIT, same holder).
- **Verdict: allowed.** MIT.

### One

- **Original:** the One Dark and One Light themes of the Atom editor, by GitHub. They have
  standalone repositories,
  [`atom/one-dark-syntax`](https://github.com/atom/one-dark-syntax/tree/9c96f4454362267ac45322063e193ccf9d2debb1)
  and [`atom/one-light-syntax`](https://github.com/atom/one-light-syntax/tree/d84579027410c576086dfca14d934c4bd74b0438)
  (last commits 2018-09), whose readmes send readers to
  [`atom/atom`](https://github.com/atom/atom/tree/1c3bd35ce238dc0491def9e1780d04748d8e18af/packages).
  `one-dark-syntax` and `atom/atom` are archived. **Use the copies in `atom/atom`:** One
  Light's `colors.less` differs there (two orange values; the file's last change is from
  2021) while its version number is the same.
- **Version:** commit `1c3bd35` (2022-11-22); syntax packages 1.8.4, UI packages 1.12.5.
- **Licence:** MIT text in each package
  ([dark syntax](https://github.com/atom/atom/blob/1c3bd35ce238dc0491def9e1780d04748d8e18af/packages/one-dark-syntax/LICENSE.md),
  [light syntax](https://github.com/atom/atom/blob/1c3bd35ce238dc0491def9e1780d04748d8e18af/packages/one-light-syntax/LICENSE.md),
  [dark UI](https://github.com/atom/atom/blob/1c3bd35ce238dc0491def9e1780d04748d8e18af/packages/one-dark-ui/LICENSE.md),
  [light UI](https://github.com/atom/atom/blob/1c3bd35ce238dc0491def9e1780d04748d8e18af/packages/one-light-ui/LICENSE.md)).
  The UI packages carry a different year, so ship both lines if UI faces draw on them.
- **Authors:** GitHub Inc. Individual authors were not looked up.
- **Naming and branding:** none found in the licences and syntax readmes.
- **Variants:** One Dark, One Light.
- **Palette:** [`packages/one-dark-syntax/styles`](https://github.com/atom/atom/tree/1c3bd35ce238dc0491def9e1780d04748d8e18af/packages/one-dark-syntax/styles)
  and [`packages/one-light-syntax/styles`](https://github.com/atom/atom/tree/1c3bd35ce238dc0491def9e1780d04748d8e18af/packages/one-light-syntax/styles)
  (`colors.less`, with colours as HSL and some derived by Less functions).
- **Terminal colours: none** in `colors.less` or `syntax-variables.less`.
- **Ports read, all MIT, none of them the original:**

  | Port | Copyright | Light | Terminal colours |
  |---|---|---|---|
  | [`joshdick/onedark.vim`](https://github.com/joshdick/onedark.vim/tree/47bec7a6196a843dad195d2666c3ac84c6e80c78) | 2015 Joshua Dick | None mentioned | Yes (`colors/onedark.vim`) |
  | [`navarasu/onedark.nvim`](https://github.com/navarasu/onedark.nvim/tree/fb4483e4365938bbe4be5d1538cbbe9b7fd18409) | 2021 Navarasu | Yes | Yes (`lua/onedark/terminal.lua`) |
  | [`olimorris/onedarkpro.nvim`](https://github.com/olimorris/onedarkpro.nvim/tree/24c806cb85c1f84d9faaff457cf7aa87c685a070) | 2023 Oli Morris | Not checked | Not checked |
  | [`rakr/vim-one`](https://github.com/rakr/vim-one/tree/187f5c85b682c1933f8780d4d419c55d26a82e24) | 2016 Ramzi Akremi | Yes | None found in `colors/one.vim` |

- **Verdict: allowed.** MIT. Terminal colours are [question 3](#questions-for-the-owner).

### Rosé Pine

- **Original:** the Rosé Pine organisation:
  [`rose-pine/rose-pine-palette`](https://github.com/rose-pine/rose-pine-palette/tree/92af52b465ab6e47437aca223c9b8d3009a2023b)
  (formerly `rose-pine/palette`), with the project page
  [`rose-pine/rose-pine-theme`](https://github.com/rose-pine/rose-pine-theme/tree/781bb844aae0bcec2763b23a4c7d3cc6aede780c)
  and the official [`rose-pine/neovim`](https://github.com/rose-pine/neovim/tree/ff483051a47e27d84bdef47703538df1ed9f4a47).
- **Version:** palette commit `92af52b` (2025-11-05), not the commit of tag v4.0.1; neovim
  commit `ff48305` (2026-05-15), not the commit of tag v3.0.2.
- **Licence:** MIT in all three
  ([palette](https://github.com/rose-pine/rose-pine-palette/blob/92af52b465ab6e47437aca223c9b8d3009a2023b/LICENSE),
  [theme](https://github.com/rose-pine/rose-pine-theme/blob/781bb844aae0bcec2763b23a4c7d3cc6aede780c/LICENSE),
  [neovim](https://github.com/rose-pine/neovim/blob/ff483051a47e27d84bdef47703538df1ed9f4a47/LICENSE)).
- **Authors:** "mvllow" on the palette (no year), "Rosé Pine" on the others.
- **Naming and branding:** none found. The project page offers
  [logo and icon files](https://github.com/rose-pine/rose-pine-theme/tree/781bb844aae0bcec2763b23a4c7d3cc6aede780c/assets);
  Vyne has no need to ship them.
- **Variants:** Main and Moon (dark), Dawn (light).
- **Palette:** [`palette.json`](https://github.com/rose-pine/rose-pine-palette/blob/92af52b465ab6e47437aca223c9b8d3009a2023b/palette.json)
  (roles by variant). Terminal colours: lines 1191–1206 of
  [`lua/rose-pine.lua`](https://github.com/rose-pine/neovim/blob/ff483051a47e27d84bdef47703538df1ed9f4a47/lua/rose-pine.lua).
- **Verdict: allowed.** MIT.

### Solarized

- **Original:** [`altercation/solarized`](https://github.com/altercation/solarized/tree/62f656a02f93c5190a8753159e34b385588d5ff3).
- **Version:** commit `62f656a` (2018-04-02). The readme calls the current release
  v1.0.0beta2, for which no tag was listed.
- **Licence:** MIT text ([LICENSE](https://github.com/altercation/solarized/blob/62f656a02f93c5190a8753159e34b385588d5ff3/LICENSE)).
  The `xfce4-terminal` folder has its own, naming Sasha Gerrand; it matters only if files
  are taken from that folder.
- **Authors:** Ethan Schoonover.
- **Naming and branding:** none found.
- **Variants:** dark and light.
- **Palette and terminal colours:** the table from line 346 of the
  [readme](https://github.com/altercation/solarized/blob/62f656a02f93c5190a8753159e34b385588d5ff3/README.md),
  which gives every colour a terminal slot; the Vim theme is in
  [`vim-colors-solarized`](https://github.com/altercation/solarized/blob/62f656a02f93c5190a8753159e34b385588d5ff3/vim-colors-solarized/colors/solarized.vim).
- **Verdict: allowed.** MIT.

### Tokyo Night

- **Original:** the VS Code theme by Enkia,
  [`tokyo-night/tokyo-night-vscode-theme`](https://github.com/tokyo-night/tokyo-night-vscode-theme/tree/7c0f11eaef322f293621ca7befe462214b7ea468)
  (formerly `enkia/tokyo-night-vscode-theme`).
- **Version:** 1.1.2 in `package.json`, commit `7c0f11e` (2025-02-05); no tags were
  listed.
- **Licence:** MIT ([LICENSE.txt](https://github.com/tokyo-night/tokyo-night-vscode-theme/blob/7c0f11eaef322f293621ca7befe462214b7ea468/LICENSE.txt)).
- **Authors:** Enkia.
- **Naming and branding:** none found. The readme credits the extension's icon to a third
  party; do not ship the icon.
- **Variants:** Night and Storm (dark), Light.
- **Palette:** [`themes/`](https://github.com/tokyo-night/tokyo-night-vscode-theme/tree/7c0f11eaef322f293621ca7befe462214b7ea468/themes),
  one JSON file for each, with 16 `terminal.ansi…` keys in each.
- **Other ports:**
  - [`folke/tokyonight.nvim`](https://github.com/folke/tokyonight.nvim/tree/d8e9ca64c0b8e574051f14bf1486ecd12b81de89)
    (read at commit `d8e9ca6`, 2026-11-29; the newest tag is v4.14.1) says it was ported
    from Enkia's theme. **Apache-2.0**
    ([LICENSE](https://github.com/folke/tokyonight.nvim/blob/d8e9ca64c0b8e574051f14bf1486ecd12b81de89/LICENSE)):
    the standard text, with the appendix's copyright placeholder left unfilled and no
    `NOTICE` file; the licence file states no holder. Styles: Night, Storm, Moon (dark)
    and Day (light), Day being computed from another style. Palettes in
    `lua/tokyonight/colors/`.
  - [`ghifarit53/tokyonight-vim`](https://github.com/ghifarit53/tokyonight-vim/tree/4e82e0f0452a6ce8f387828ec71013015515035a),
    MIT, 2020 Ghifari Taqiuddin.
- **Verdict: allowed** from the original. Apache-2.0 is also compatible with
  AGPL-3.0-or-later; taking from the Neovim port would mean shipping that text and marking
  changed files (section 4 of the licence).

## Notices

For the file of notices. Check each entry against the commit the theme is finally written
from.

### MIT text

The text from "Permission is hereby granted" to the end was identical, once whitespace was
collapsed, in the MIT licence file of every repository in the table below, and of
`catppuccin/catppuccin`, `catppuccin/nvim`, `atom/one-dark-syntax`,
`atom/one-light-syntax`, `joshdick/onedark.vim` and `navarasu/onedark.nvim`. Headings
differ ("MIT License", "The MIT License (MIT)", "MIT License (MIT)" or none). The licences
of the other ports named above were read only as far as the heading and copyright line.

```text
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### Copyright lines, as written

| Theme | Source and commit | Copyright line |
|---|---|---|
| Catppuccin | [`catppuccin/palette@07d02aa`](https://github.com/catppuccin/palette/blob/07d02aa110ef9eb7e7427afca5c73ba9cf7f8ebd/LICENSE) | `Copyright (c) 2021 Catppuccin` |
| Dracula | [`dracula/dracula-theme@f7dd2bb`](https://github.com/dracula/dracula-theme/blob/f7dd2bb6a8a35637a398e8a8a3a0bab5174aa18d/LICENSE) | `Copyright (c) 2023 Dracula Theme` |
| Dracula | [`dracula/spec@ccf5974`](https://github.com/dracula/spec/blob/ccf5974d14ec06933332673d34f55aebce28b7d4/LICENSE) | `Copyright (c) 2020 Dracula Theme` |
| Dracula | [`dracula/cursor@21e4edd`](https://github.com/dracula/cursor/blob/21e4edd687bdd5f38e1607c69f19f30cbde22c36/LICENSE) | `Copyright (c) 2023 Dracula Theme` |
| Everforest | [`sainnhe/everforest@85a86eb`](https://github.com/sainnhe/everforest/blob/85a86eb62409e3ec88713bff3d1b9d7374e112e4/LICENSE) | `Copyright (c) 2019 sainnhe` |
| Kanagawa | [`rebelot/kanagawa.nvim@bb85e4b`](https://github.com/rebelot/kanagawa.nvim/blob/bb85e4bfc8d89b0e62c8fa53ccdd13d12e2f77b3/LICENSE) | `Copyright (c) 2021 Tommaso Laurenzi` |
| Nord | [`nordtheme/nord@1cef716`](https://github.com/nordtheme/nord/blob/1cef71605416a222e57225b544540ce0fcec18d4/license) | `Copyright (c) 2016-present Sven Greb <development@svengreb.de> (https://www.svengreb.de)` |
| Nord | [`nordtheme/alacritty@9949642`](https://github.com/nordtheme/alacritty/blob/9949642f3903e8fcb62bfc03f09410e3d78440c2/license) | the same line |
| One (syntax) | [`atom/atom@1c3bd35`](https://github.com/atom/atom/blob/1c3bd35ce238dc0491def9e1780d04748d8e18af/packages/one-dark-syntax/LICENSE.md), both packages | `Copyright (c) 2016 GitHub Inc.` |
| One (UI) | [`atom/atom@1c3bd35`](https://github.com/atom/atom/blob/1c3bd35ce238dc0491def9e1780d04748d8e18af/packages/one-dark-ui/LICENSE.md), both packages | `Copyright (c) 2014 GitHub Inc.` |
| Rosé Pine | [`rose-pine/rose-pine-palette@92af52b`](https://github.com/rose-pine/rose-pine-palette/blob/92af52b465ab6e47437aca223c9b8d3009a2023b/LICENSE) | `Copyright (c) mvllow` |
| Rosé Pine | [`rose-pine/neovim@ff48305`](https://github.com/rose-pine/neovim/blob/ff483051a47e27d84bdef47703538df1ed9f4a47/LICENSE) | `Copyright (c) 2023 Rosé Pine` |
| Rosé Pine | [`rose-pine/rose-pine-theme@781bb84`](https://github.com/rose-pine/rose-pine-theme/blob/781bb844aae0bcec2763b23a4c7d3cc6aede780c/LICENSE) | `Copyright (c) 2023 Rosé Pine` |
| Solarized | [`altercation/solarized@62f656a`](https://github.com/altercation/solarized/blob/62f656a02f93c5190a8753159e34b385588d5ff3/LICENSE) | `Copyright (c) 2011 Ethan Schoonover` |
| Tokyo Night | [`tokyo-night/tokyo-night-vscode-theme@7c0f11e`](https://github.com/tokyo-night/tokyo-night-vscode-theme/blob/7c0f11eaef322f293621ca7befe462214b7ea468/LICENSE.txt) | `Copyright (c) 2018-present Enkia` |
| Gruvbox | none upstream | none |

### Apache-2.0

Only if the Tokyo Night Neovim port is used: the full text is
[its licence file](https://github.com/folke/tokyonight.nvim/blob/d8e9ca64c0b8e574051f14bf1486ecd12b81de89/LICENSE),
which differs from <https://www.apache.org/licenses/LICENSE-2.0.txt> only by a blank line.

## Not verified

- Trademark registers, for any name.
- Terms on project pages other than those named above.
- Whether each project had the right to license everything in it (contributors' work, for
  example); the licence files were taken as written.
- Whether ports' colours match their originals, except Dracula's terminal colours.
