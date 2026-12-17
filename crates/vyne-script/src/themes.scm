;; The built-in themes written again from popular open-source ones, each with the
;; original's colours. The colours of each are in the order of %palette-roles; where
;; an original has none for a role, it is a blend of its own colours into its
;; background (the terminal's background colours are 25% of each terminal colour,
;; and its bright colours are the same as the normal ones). Their authors, sources and licences are in docs/theme-notices.md.

(define %palette-roles
  (list "bg" "surface" "raised" "current-line" "selection" "menu-selected" "border"
        "text" "muted" "subtle" "accent" "cursor" "error" "warning" "info" "success"
        "keyword" "function" "type" "string" "number" "comment" "mention"
        "diff-added" "diff-removed" "diff-added-word" "diff-removed-word"
        "merge-ours" "merge-base" "merge-theirs"
        "terminal-black" "terminal-red" "terminal-green" "terminal-yellow"
        "terminal-blue" "terminal-magenta" "terminal-cyan" "terminal-white"
        "terminal-on-black" "terminal-on-red" "terminal-on-green" "terminal-on-yellow"
        "terminal-on-blue" "terminal-on-magenta" "terminal-on-cyan" "terminal-on-white"))

(define (%palette-hash roles colours table)
  (if (null? roles)
      table
      (%palette-hash (cdr roles) (cdr colours)
                     (hash-insert table (car roles) (car colours)))))

;; Every face Vyne Night and Day give, from the colours of a palette.
(define (%palette-theme name appearance colours)
  (unless (= (length colours) (length %palette-roles))
    (error "a built-in theme needs a colour for each role:" name))
  (define table (%palette-hash %palette-roles colours (hash)))
  (define (c role) (hash-try-get table role))
  (define-theme name appearance
    (list (%back "bg" (c "bg"))
          (%back "surface" (c "surface"))
          (%back "raised" (c "raised"))
          (%back "current-line" (c "current-line"))
          (%back "selection" (c "selection"))
          (%back "menu" (c "surface"))
          (%back "menu-selected" (c "menu-selected"))
          (%fore "prompt" (c "warning"))
          (%fore "key" (c "number"))
          (%fore "border" (c "border"))
          (%fore "text" (c "text"))
          (%fore "muted" (c "muted"))
          (%fore "subtle" (c "subtle"))
          (%fore "accent" (c "accent"))
          (%back "cursor" (c "cursor"))
          (%fore "error" (c "error"))
          (%fore "warning" (c "warning"))
          (%fore "info" (c "info"))
          (%fore "success" (c "success"))
          (%fore "keyword" (c "keyword"))
          (%fore "function" (c "function"))
          (%fore "type" (c "type"))
          (%fore "string" (c "string"))
          (%fore "number" (c "number"))
          (%fore "comment" (c "comment"))
          (%fore "code-lens" (c "comment"))
          (%fore "fold-marker" (c "subtle"))
          (%fore "inlay-hint" (c "comment"))
          (%back "diff-heading" (c "surface"))
          (%back "symbol-highlight" (c "menu-selected"))
          (%back "diff-added" (c "diff-added"))
          (%back "diff-removed" (c "diff-removed"))
          (%back "diff-added-word" (c "diff-added-word") "underline")
          (%back "diff-removed-word" (c "diff-removed-word") "underline")
          (%fore "git-added" (c "success"))
          (%fore "git-changed" (c "warning"))
          (%fore "git-removed" (c "error"))
          (%back "merge-ours" (c "merge-ours"))
          (%back "merge-base" (c "merge-base"))
          (%back "merge-theirs" (c "merge-theirs"))
          (%fore "terminal-black" (c "terminal-black"))
          (%fore "terminal-red" (c "terminal-red"))
          (%fore "terminal-green" (c "terminal-green"))
          (%fore "terminal-yellow" (c "terminal-yellow"))
          (%fore "terminal-blue" (c "terminal-blue"))
          (%fore "terminal-magenta" (c "terminal-magenta"))
          (%fore "terminal-cyan" (c "terminal-cyan"))
          (%fore "terminal-white" (c "terminal-white"))
          (%fore "terminal-bright-black" (c "terminal-black"))
          (%fore "terminal-bright-red" (c "terminal-red"))
          (%fore "terminal-bright-green" (c "terminal-green"))
          (%fore "terminal-bright-yellow" (c "terminal-yellow"))
          (%fore "terminal-bright-blue" (c "terminal-blue"))
          (%fore "terminal-bright-magenta" (c "terminal-magenta"))
          (%fore "terminal-bright-cyan" (c "terminal-cyan"))
          (%fore "terminal-bright-white" (c "terminal-white"))
          (%back "terminal-on-black" (c "terminal-on-black"))
          (%back "terminal-on-red" (c "terminal-on-red"))
          (%back "terminal-on-green" (c "terminal-on-green"))
          (%back "terminal-on-yellow" (c "terminal-on-yellow"))
          (%back "terminal-on-blue" (c "terminal-on-blue"))
          (%back "terminal-on-magenta" (c "terminal-on-magenta"))
          (%back "terminal-on-cyan" (c "terminal-on-cyan"))
          (%back "terminal-on-white" (c "terminal-on-white"))
          (list "terminal-bold" "bold")
          (%fore "mention" (c "mention") "bold")
          (%fore "ui-heading" (c "text") "bold")
          (list "status-badge" "foreground" (c "bg") "background" (c "subtle"))
          (list "status-badge-modified" "foreground" (c "bg") "background" (c "warning"))
          (list "status-badge-read-only" "foreground" (c "bg") "background" (c "info"))
          (list "status-name" "bold")
          (%fore "status-branch" (c "subtle"))
          (%fore "link" (c "info") "underline")
          (%fore "compile-place" (c "info") "underline")
          (%fore "diagnostic-error" (c "error") "underline")
          (%fore "diagnostic-warning" (c "warning") "underline")
          (%fore "diagnostic-info" (c "info") "underline")
          (%fore "diagnostic-unused" (c "comment") "underline")
          (%fore "misspelling" (c "warning") "underline")
          (%back "isearch" (c "merge-theirs") "underline")
          (%back "lazy-highlight" (c "merge-ours")))))

;; Catppuccin Latte
(%palette-theme "catppuccin-latte" "light"
  (list "#eff1f5" "#e6e9ef" "#ccd0da" "#ccd0da" "#bcc0cc" "#bcc0cc"
        "#bcc0cc" "#4c4f69" "#6c6f85" "#9ca0b0" "#8839ef" "#dc8a78"
        "#d20f39" "#df8e1d" "#1e66f5" "#40a02b" "#8839ef" "#1e66f5"
        "#df8e1d" "#40a02b" "#fe640b" "#8c8fa1" "#ea76cb" "#d3e4d5"
        "#eacdd7" "#acd2a8" "#e49bae" "#cedbf5" "#e3e6eb" "#dfd4f4"
        "#6c6f85" "#d20f39" "#40a02b" "#df8e1d" "#1e66f5" "#ea76cb"
        "#179299" "#4c4f69"
        "#ced0d9" "#e8b8c6" "#c3ddc2" "#ebd8bf"
        "#bbcef5" "#eed2ea" "#b9d9de" "#c6c8d2"))

;; Catppuccin Frappe
(%palette-theme "catppuccin-frappe" "dark"
  (list "#303446" "#292c3c" "#414559" "#414559" "#51576d" "#51576d"
        "#51576d" "#c6d0f5" "#a5adce" "#737994" "#ca9ee6" "#f2d5cf"
        "#e78284" "#e5c890" "#8caaee" "#a6d189" "#ca9ee6" "#8caaee"
        "#e5c890" "#a6d189" "#ef9f76" "#838ba7" "#f4b8e4" "#434d51"
        "#4d4050" "#5d705f" "#76525e" "#3f4761" "#393e51" "#494560"
        "#626880" "#e78284" "#a6d189" "#e5c890" "#8caaee" "#f4b8e4"
        "#81c8be" "#a5adce"
        "#3c4154" "#5e4856" "#4e5b57" "#5d5958"
        "#475270" "#61556e" "#445964" "#4d5268"))

;; Catppuccin Macchiato
(%palette-theme "catppuccin-macchiato" "dark"
  (list "#24273a" "#1e2030" "#363a4f" "#363a4f" "#494d64" "#494d64"
        "#494d64" "#cad3f5" "#a5adcb" "#6e738d" "#c6a0f6" "#f4dbd6"
        "#ed8796" "#eed49f" "#8aadf4" "#a6da95" "#c6a0f6" "#8aadf4"
        "#eed49f" "#a6da95" "#f5a97f" "#8087a2" "#f5bde6" "#394449"
        "#443649" "#556b5d" "#704b5d" "#343c58" "#2e3246" "#3e3a58"
        "#5b6078" "#ed8796" "#a6da95" "#eed49f" "#8aadf4" "#f5bde6"
        "#8bd5ca" "#a5adcb"
        "#32354a" "#563f51" "#445451" "#565253"
        "#3e4868" "#584c65" "#3e525e" "#44485e"))

;; Catppuccin Mocha
(%palette-theme "catppuccin-mocha" "dark"
  (list "#1e1e2e" "#181825" "#313244" "#313244" "#45475a" "#45475a"
        "#45475a" "#cdd6f4" "#a6adc8" "#6c7086" "#cba6f7" "#f5e0dc"
        "#f38ba8" "#f9e2af" "#89b4fa" "#a6e3a1" "#cba6f7" "#89b4fa"
        "#f9e2af" "#a6e3a1" "#fab387" "#7f849c" "#f5c2e7" "#343e40"
        "#402f42" "#52695a" "#6f475c" "#2f364f" "#29293a" "#3a344e"
        "#585b70" "#f38ba8" "#a6e3a1" "#f9e2af" "#89b4fa" "#f5c2e7"
        "#94e2d5" "#a6adc8"
        "#2c2d3e" "#53394c" "#404f4b" "#554f4e"
        "#394461" "#54475c" "#3c4f58" "#404254"))

;; Dracula
(%palette-theme "dracula" "dark"
  (list "#282a36" "#21222c" "#44475a" "#363848" "#44475a" "#44475a"
        "#44475a" "#f8f8f2" "#afb0b0" "#6272a4" "#bd93f9" "#f8f8f2"
        "#ff5555" "#f1fa8c" "#8be9fd" "#50fa7b" "#ff79c6" "#50fa7b"
        "#8be9fd" "#f1fa8c" "#bd93f9" "#6272a4" "#ffb86c" "#2e4b41"
        "#4a313b" "#377950" "#7a3a42" "#384956" "#303445" "#4a374d"
        "#6272a4" "#ff5555" "#50fa7b" "#f1fa8c" "#bd93f9" "#ff79c6"
        "#8be9fd" "#f8f8f2"
        "#363c52" "#5e353e" "#325e47" "#5a5e4c"
        "#4d4467" "#5e3e5a" "#415a68" "#5c5e65"))

;; Alucard (Dracula light)
(%palette-theme "alucard" "light"
  (list "#fffbeb" "#f6f2e3" "#ede9db" "#eae6d5" "#cfcfde" "#cfcfde"
        "#dbd8ca" "#1f1f1f" "#62615c" "#6c664b" "#644ac9" "#1f1f1f"
        "#cb3a2a" "#a34d14" "#036a96" "#14710a" "#a3144d" "#14710a"
        "#036a96" "#846e15" "#644ac9" "#6c664b" "#a34d14" "#d9e5c7"
        "#f7dccc" "#a6c796" "#ebb2a2" "#d7e4dd" "#eae6d5" "#f0d6d2"
        "#6c664b" "#cb3a2a" "#14710a" "#846e15" "#644ac9" "#a3144d"
        "#036a96" "#1f1f1f"
        "#dad6c3" "#f2cbbb" "#c4d8b3" "#e0d8b6"
        "#d8cfe2" "#e8c1c4" "#c0d7d6" "#c7c4b8"))

;; Everforest dark hard
(%palette-theme "everforest-dark-hard" "dark"
  (list "#272e33" "#1e2326" "#374145" "#2e383c" "#4c3743" "#414b50"
        "#495156" "#d3c6aa" "#9da9a0" "#859289" "#a7c080" "#d3c6aa"
        "#e67e80" "#dbbc7f" "#7fbbb3" "#a7c080" "#e67e80" "#a7c080"
        "#dbbc7f" "#83c092" "#d699b6" "#859289" "#e69875" "#3c4841"
        "#493b40" "#586550" "#704c50" "#384b55" "#45443c" "#463f48"
        "#414b50" "#e67e80" "#a7c080" "#dbbc7f" "#7fbbb3" "#d699b6"
        "#83c092" "#d3c6aa"
        "#2e353a" "#574246" "#475246" "#545246"
        "#3d5153" "#534954" "#3e524b" "#525451"))

;; Everforest light hard
(%palette-theme "everforest-light-hard" "light"
  (list "#fffbef" "#f2efdf" "#f2efdf" "#f8f5e4" "#f0f2d4" "#edeada"
        "#e8e5d5" "#5c6a72" "#829181" "#939f91" "#8da101" "#5c6a72"
        "#f85552" "#dfa000" "#3a94c5" "#8da101" "#f85552" "#8da101"
        "#dfa000" "#35a77c" "#df69ba" "#939f91" "#f57d26" "#f3f5d9"
        "#ffe7de" "#d4d995" "#fcbcb3" "#ecf5ed" "#fef2d5" "#fceced"
        "#5c6a72" "#f85552" "#8da101" "#dfa000" "#3a94c5" "#df69ba"
        "#35a77c" "#5c6a72"
        "#d6d7d0" "#fdd2c8" "#e2e4b4" "#f7e4b3"
        "#cee1e4" "#f7d6e2" "#cce6d2" "#d6d7d0"))

;; Everforest dark medium
(%palette-theme "everforest-dark-medium" "dark"
  (list "#2d353b" "#232a2e" "#3d484d" "#343f44" "#543a48" "#475258"
        "#4f585e" "#d3c6aa" "#9da9a0" "#859289" "#a7c080" "#d3c6aa"
        "#e67e80" "#dbbc7f" "#7fbbb3" "#a7c080" "#e67e80" "#a7c080"
        "#dbbc7f" "#83c092" "#d699b6" "#859289" "#e69875" "#425047"
        "#514045" "#5b6a55" "#735155" "#3a515d" "#4d4c43" "#4a444e"
        "#475258" "#e67e80" "#a7c080" "#dbbc7f" "#7fbbb3" "#d699b6"
        "#83c092" "#d3c6aa"
        "#343c42" "#5b474c" "#4c584c" "#58574c"
        "#425659" "#574e5a" "#425851" "#565957"))

;; Everforest light medium
(%palette-theme "everforest-light-medium" "light"
  (list "#fdf6e3" "#efebd4" "#efebd4" "#f4f0d9" "#eaedc8" "#e6e2cc"
        "#e0dcc7" "#5c6a72" "#829181" "#939f91" "#8da101" "#5c6a72"
        "#f85552" "#dfa000" "#3a94c5" "#8da101" "#f85552" "#8da101"
        "#dfa000" "#35a77c" "#df69ba" "#939f91" "#f57d26" "#f0f1d2"
        "#fde3da" "#d2d68d" "#fbb9ac" "#e9f0e9" "#faedcd" "#fae8e2"
        "#5c6a72" "#f85552" "#8da101" "#dfa000" "#3a94c5" "#df69ba"
        "#35a77c" "#5c6a72"
        "#d5d3c7" "#fccebf" "#e1e1aa" "#f6e0aa"
        "#ccdedc" "#f6d3d9" "#cbe2c9" "#d5d3c7"))

;; Everforest dark soft
(%palette-theme "everforest-dark-soft" "dark"
  (list "#333c43" "#293136" "#434f55" "#3a464c" "#5c3f4f" "#4d5960"
        "#555f66" "#d3c6aa" "#9da9a0" "#859289" "#a7c080" "#d3c6aa"
        "#e67e80" "#dbbc7f" "#7fbbb3" "#a7c080" "#e67e80" "#a7c080"
        "#dbbc7f" "#83c092" "#d699b6" "#859289" "#e69875" "#48584e"
        "#59464c" "#5f6e5a" "#77555a" "#3f5865" "#55544a" "#4e4953"
        "#4d5960" "#e67e80" "#a7c080" "#dbbc7f" "#7fbbb3" "#d699b6"
        "#83c092" "#d3c6aa"
        "#3a434a" "#604c52" "#505d52" "#5d5c52"
        "#465c5f" "#5c5360" "#475d57" "#5b5e5d"))

;; Everforest light soft
(%palette-theme "everforest-light-soft" "light"
  (list "#f3ead3" "#e5dfc5" "#e5dfc5" "#eae4ca" "#e1e4bd" "#ddd8be"
        "#d8d3ba" "#5c6a72" "#829181" "#939f91" "#8da101" "#5c6a72"
        "#f85552" "#dfa000" "#3a94c5" "#8da101" "#f85552" "#8da101"
        "#dfa000" "#35a77c" "#df69ba" "#939f91" "#f57d26" "#e5e6c5"
        "#fadbd0" "#ccce83" "#f5b1a2" "#e1e7dd" "#f1e4c5" "#f1ddd4"
        "#5c6a72" "#f85552" "#8da101" "#dfa000" "#3a94c5" "#df69ba"
        "#35a77c" "#5c6a72"
        "#cdcabb" "#f4c5b3" "#dad89e" "#eed89e"
        "#c5d4d0" "#eecacd" "#c4d9bd" "#cdcabb"))

;; Gruvbox dark
(%palette-theme "gruvbox-dark" "dark"
  (list "#282828" "#3c3836" "#504945" "#3c3836" "#665c54" "#504945"
        "#665c54" "#ebdbb2" "#a89984" "#928374" "#fe8019" "#ebdbb2"
        "#fb4934" "#fabd2f" "#83a598" "#b8bb26" "#fb4934" "#b8bb26"
        "#fabd2f" "#b8bb26" "#d3869b" "#928374" "#8ec07c" "#3f4028"
        "#4a2d2a" "#5f6027" "#78352d" "#373c3a" "#4a4029" "#43373a"
        "#665c54" "#cc241d" "#98971a" "#d79921" "#458588" "#b16286"
        "#689d6a" "#a89984"
        "#383533" "#512725" "#444424" "#544426"
        "#2f3f40" "#4a3640" "#384538" "#48443f"))

;; Gruvbox light
(%palette-theme "gruvbox-light" "light"
  (list "#fbf1c7" "#ebdbb2" "#d5c4a1" "#ebdbb2" "#d5c4a1" "#d5c4a1"
        "#bdae93" "#3c3836" "#7c6f64" "#928374" "#af3a03" "#3c3836"
        "#9d0006" "#b57614" "#076678" "#79740e" "#9d0006" "#79740e"
        "#b57614" "#79740e" "#8f3f71" "#928374" "#427b58" "#e6dda9"
        "#eccaa8" "#cac281" "#d7957e" "#d4dbba" "#f0ddaa" "#ead5b9"
        "#665c54" "#cc241d" "#98971a" "#d79921" "#458588" "#b16286"
        "#689d6a" "#3c3836"
        "#d6ccaa" "#efbe9c" "#e2da9c" "#f2db9e"
        "#ced6b7" "#e8cdb7" "#d6dcb0" "#cbc3a3"))

;; Kanagawa Wave
(%palette-theme "kanagawa-wave" "dark"
  (list "#1f1f28" "#1a1a22" "#2a2a37" "#2a2a37" "#223249" "#363646"
        "#363646" "#dcd7ba" "#c8c093" "#54546d" "#7e9cd8" "#dcd7ba"
        "#e82424" "#ff9e3b" "#658594" "#98bb6c" "#957fb8" "#7e9cd8"
        "#7aa89f" "#98bb6c" "#d27e99" "#727169" "#ffa066" "#2b3328"
        "#43242b" "#4d5a42" "#6b2126" "#252535" "#49443c" "#322e3f"
        "#727169" "#c34043" "#76946a" "#c0a36e" "#7e9cd8" "#957fb8"
        "#6a9589" "#c8c093"
        "#343438" "#48272f" "#353c38" "#47403a"
        "#373e54" "#3c374c" "#323c40" "#494743"))

;; Kanagawa Dragon
(%palette-theme "kanagawa-dragon" "dark"
  (list "#181616" "#1d1c19" "#282727" "#282727" "#223249" "#393836"
        "#393836" "#c5c9c5" "#c8c093" "#625e5a" "#8ba4b0" "#c5c9c5"
        "#e82424" "#ff9e3b" "#658594" "#98bb6c" "#8992a7" "#8ba4b0"
        "#8ea4a2" "#8a9a7b" "#a292a3" "#737c73" "#b6927b" "#2b3328"
        "#43242b" "#495537" "#671b1b" "#252535" "#49443c" "#2a2a2d"
        "#a6a69c" "#c4746e" "#8a9a7b" "#c4b28a" "#8ba4b0" "#a292a3"
        "#8ea4a2" "#c8c093"
        "#3c3a38" "#432e2c" "#34372f" "#433d33"
        "#353a3c" "#3a3539" "#363a39" "#444035"))

;; Kanagawa Lotus
(%palette-theme "kanagawa-lotus" "light"
  (list "#f2ecbc" "#e5ddb0" "#e7dba0" "#e7dba0" "#c9cbd1" "#e4d794"
        "#e4d794" "#545464" "#43436c" "#a09cac" "#4d699b" "#545464"
        "#e82424" "#e98a00" "#5a7785" "#6f894e" "#624c83" "#4d699b"
        "#597b75" "#6f894e" "#b35b79" "#8a8980" "#cc6d00" "#b7d0ae"
        "#d9a594" "#c0c692" "#eea082" "#d7e3d8" "#f9d791" "#dbd2b3"
        "#8a8980" "#c84053" "#6f894e" "#77713f" "#4d699b" "#b35b79"
        "#597b75" "#545464"
        "#d8d3ad" "#e8c1a2" "#d1d3a0" "#d3cd9d"
        "#c9cbb4" "#e2c8ab" "#ccd0aa" "#cac6a6"))

;; Nord
(%palette-theme "nord" "dark"
  (list "#2e3440" "#3b4252" "#434c5e" "#3b4252" "#434c5e" "#434c5e"
        "#4c566a" "#d8dee9" "#e5e9f0" "#4c566a" "#88c0d0" "#d8dee9"
        "#bf616a" "#ebcb8b" "#81a1c1" "#a3be8c" "#81a1c1" "#88c0d0"
        "#8fbcbb" "#a3be8c" "#b48ead" "#6f788a" "#d08770" "#414a4c"
        "#453b47" "#5a685d" "#654550" "#3b4555" "#323946" "#3b4555"
        "#4c566a" "#bf616a" "#a3be8c" "#ebcb8b" "#81a1c1" "#b48ead"
        "#88c0d0" "#e5e9f0"
        "#363c4a" "#523f4a" "#4b5653" "#5d5a53"
        "#434f60" "#504a5b" "#445764" "#5c616c"))

;; One Dark
(%palette-theme "one-dark" "dark"
  (list "#282c34" "#2f333b" "#353942" "#30343c" "#364d63" "#334659"
        "#3c4049" "#abb2bf" "#828997" "#5c6370" "#61afef" "#528bff"
        "#e06c75" "#e5c07b" "#61afef" "#98c379" "#c678dd" "#61afef"
        "#e5c07b" "#98c379" "#d19a66" "#5c6370" "#be5046" "#3a443f"
        "#45363e" "#53654e" "#6e444d" "#314152" "#2f343c" "#41384f"
        "#5c6370" "#e06c75" "#98c379" "#e5c07b" "#61afef" "#c678dd"
        "#56b6c2" "#abb2bf"
        "#353a43" "#563c44" "#445245" "#575146"
        "#364d63" "#503f5e" "#344e58" "#494e57"))

;; One Light
(%palette-theme "one-light" "light"
  (list "#fafafa" "#f0f0f1" "#e7e7e8" "#eeeeef" "#ccdaf8" "#d5e0f8"
        "#ddddde" "#383a42" "#696c77" "#a0a1a7" "#4078f2" "#526fff"
        "#e45649" "#cb7701" "#4078f2" "#50a14f" "#a626a4" "#4078f2"
        "#cb7701" "#50a14f" "#b76b01" "#a0a1a7" "#ca1243" "#dfecdf"
        "#f6e0de" "#b9d8b9" "#f2bcb7" "#dce5f9" "#edeeee" "#edd8ec"
        "#a0a1a7" "#e45649" "#50a14f" "#cb7701" "#4078f2" "#a626a4"
        "#0184bc" "#383a42"
        "#e4e4e5" "#f4d1ce" "#d0e4cf" "#eed9bc"
        "#ccdaf8" "#e5c5e4" "#bcdcea" "#cacacc"))

;; Rosé Pine
(%palette-theme "rose-pine" "dark"
  (list "#191724" "#1f1d2e" "#26233a" "#1f1d2e" "#26233a" "#26233a"
        "#26233a" "#e0def4" "#908caa" "#6e6a86" "#c4a7e7" "#e0def4"
        "#eb6f92" "#f6c177" "#9ccfd8" "#31748f" "#31748f" "#ebbcba"
        "#9ccfd8" "#f6c177" "#ebbcba" "#6e6a86" "#c4a7e7" "#1d2635"
        "#3b2536" "#223a4d" "#69384e" "#2e3441" "#252332" "#1d2635"
        "#908caa" "#eb6f92" "#31748f" "#f6c177" "#9ccfd8" "#c4a7e7"
        "#ebbcba" "#e0def4"
        "#373446" "#4e2d40" "#1f2e3f" "#504239"
        "#3a4551" "#443b55" "#4e404a" "#4b4958"))

;; Rosé Pine Moon
(%palette-theme "rose-pine-moon" "dark"
  (list "#232136" "#2a273f" "#393552" "#2a273f" "#393552" "#393552"
        "#393552" "#e0def4" "#908caa" "#6e6a86" "#c4a7e7" "#e0def4"
        "#eb6f92" "#f6c177" "#9ccfd8" "#3e8fb0" "#3e8fb0" "#ea9a97"
        "#9ccfd8" "#f6c177" "#ea9a97" "#6e6a86" "#c4a7e7" "#27334a"
        "#432d45" "#2d4b64" "#6f3f59" "#363d50" "#2e2b41" "#27334a"
        "#908caa" "#eb6f92" "#3e8fb0" "#f6c177" "#9ccfd8" "#c4a7e7"
        "#ea9a97" "#e0def4"
        "#3e3c53" "#55344d" "#2a3c54" "#584946"
        "#414c5e" "#4b4262" "#553f4e" "#525066"))

;; Rosé Pine Dawn
(%palette-theme "rose-pine-dawn" "light"
  (list "#faf4ed" "#fffaf3" "#f2e9e1" "#fffaf3" "#f2e9e1" "#f2e9e1"
        "#f2e9e1" "#464261" "#797593" "#9893a5" "#907aa9" "#464261"
        "#b4637a" "#ea9d34" "#56949f" "#286983" "#286983" "#d7827e"
        "#56949f" "#ea9d34" "#d7827e" "#9893a5" "#907aa9" "#d8dedc"
        "#efdddb" "#aabfc5" "#dfbdc1" "#e0e5e1" "#ece6e3" "#d8dedc"
        "#797593" "#b4637a" "#286983" "#ea9d34" "#56949f" "#907aa9"
        "#d7827e" "#464261"
        "#dad4d6" "#e8d0d0" "#c6d1d2" "#f6debf"
        "#d1dcda" "#e0d6dc" "#f1d8d1" "#cdc8ca"))

;; Solarized dark
(%palette-theme "solarized-dark" "dark"
  (list "#002b36" "#073642" "#133f4a" "#073642" "#10506d" "#0d475f"
        "#1a4049" "#839496" "#93a1a1" "#586e75" "#268bd2" "#93a1a1"
        "#dc322f" "#b58900" "#268bd2" "#859900" "#859900" "#268bd2"
        "#b58900" "#2aa198" "#d33682" "#586e75" "#cb4b16" "#153d2d"
        "#232c35" "#335521" "#542e33" "#063a4f" "#0c343f" "#153d2d"
        "#586e75" "#dc322f" "#859900" "#b58900" "#268bd2" "#d33682"
        "#2aa198" "#eee8d5"
        "#163c46" "#372d34" "#214628" "#2d4228"
        "#0a435d" "#352e49" "#0a484e" "#3c5a5e"))

;; Solarized light
(%palette-theme "solarized-light" "light"
  (list "#fdf6e3" "#eee8d5" "#e0ddcd" "#eee8d5" "#b2ccd4" "#c6d5d4"
        "#dfddd0" "#657b83" "#93a1a1" "#93a1a1" "#268bd2" "#586e75"
        "#dc322f" "#b58900" "#268bd2" "#859900" "#859900" "#268bd2"
        "#b58900" "#2aa198" "#d33682" "#93a1a1" "#cb4b16" "#eae7bf"
        "#f8d7c6" "#cfd38d" "#f0ac9f" "#dbe5e0" "#eeeada" "#eae7bf"
        "#586e75" "#dc322f" "#859900" "#b58900" "#268bd2" "#d33682"
        "#2aa198" "#073642"
        "#d4d4c8" "#f5c5b6" "#dfdfaa" "#ebdbaa"
        "#c7dbdf" "#f2c6cb" "#c8e1d0" "#c0c6bb"))

;; Tokyo Night
(%palette-theme "tokyo-night" "dark"
  (list "#1a1b26" "#16161e" "#202330" "#1e202e" "#2f3954" "#202330"
        "#101014" "#a9b1d6" "#787c99" "#363b54" "#7aa2f7" "#c0caf5"
        "#db4b4b" "#e0af68" "#7aa2f7" "#9ece6a" "#bb9af7" "#7aa2f7"
        "#0db9d7" "#9ece6a" "#ff9e64" "#51597d" "#ff9e64" "#2f3831"
        "#39232c" "#4c5f40" "#632d34" "#293147" "#1e1f2c" "#342f47"
        "#363b54" "#f7768e" "#73daca" "#e0af68" "#7aa2f7" "#bb9af7"
        "#7dcfff" "#787c99"
        "#212332" "#513240" "#304b4f" "#4c4036"
        "#323d5a" "#423b5a" "#33485c" "#323343"))

;; Tokyo Night Storm
(%palette-theme "tokyo-night-storm" "dark"
  (list "#24283b" "#1f2335" "#2c324a" "#292e42" "#374364" "#2c324a"
        "#1b1e2e" "#a9b1d6" "#8089b3" "#3b4261" "#7aa2f7" "#c0caf5"
        "#db4b4b" "#e0af68" "#7aa2f7" "#9ece6a" "#bb9af7" "#7aa2f7"
        "#2ac3de" "#9ece6a" "#ff9e64" "#5f6996" "#ff9e64" "#384343"
        "#412e3e" "#52674d" "#6a3541" "#323c59" "#272c40" "#3c3a59"
        "#414868" "#f7768e" "#73daca" "#e0af68" "#7aa2f7" "#bb9af7"
        "#7dcfff" "#8089b3"
        "#2b3046" "#593c50" "#38545f" "#534a46"
        "#3a466a" "#4a446a" "#3a526c" "#3b4059"))

;; Tokyo Night Light
(%palette-theme "tokyo-night-light" "light"
  (list "#e6e7ed" "#d6d8df" "#c1c2c7" "#dcdee3" "#bcc8de" "#c1c2c7"
        "#c1c2c7" "#343b59" "#707280" "#9da0ab" "#2959aa" "#363c4d"
        "#bd4040" "#8f5e15" "#2959aa" "#385f0d" "#65359d" "#2959aa"
        "#006c86" "#385f0d" "#965027" "#888b94" "#965027" "#cad1c9"
        "#dfccd1" "#a4b398" "#d6a8ab" "#c8d0e2" "#dcdde4" "#d1cbe0"
        "#9da0ab" "#8c4351" "#33635c" "#8f5e15" "#2959aa" "#7b43ba"
        "#006c86" "#343b59"
        "#d4d5dc" "#d0bec6" "#b9c6c9" "#d0c5b7"
        "#b7c4dc" "#cbbee0" "#acc8d3" "#babcc8"))
