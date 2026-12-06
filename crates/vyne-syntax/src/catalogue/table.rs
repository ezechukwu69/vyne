//! Written by `scripts/helix-catalogue.py` from Helix's languages.toml: do not
//! edit. Where each grammar Vyne knows of but does not compile in comes from,
//! and the queries it is given, which are Helix's (MPL-2.0).

use super::Catalogued;

pub(crate) static CATALOGUE: &[Catalogued] = &[
    Catalogued {
        name: "ada",
        from: "https://github.com/briot/tree-sitter-ada",
        revision: "ba0894efa03beb70780156b91e28c716b7a4764d",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ada/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/ada/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/ada/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "adl",
        from: "https://github.com/adl-lang/tree-sitter-adl",
        revision: "2787d04beadfbe154d3f2da6e98dc45a1b134bbf",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/adl/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/adl/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "agda",
        from: "https://github.com/tree-sitter/tree-sitter-agda",
        revision: "e8d47a6987effe34d5595baf321d82d3519a8527",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/agda/highlights.scm"),
        )],
    },
    Catalogued {
        name: "alloy",
        from: "https://github.com/mattsre/tree-sitter-alloy",
        revision: "58d462b1cdb077682b130caa324f3822aeb00b8e",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/alloy/highlights.scm"),
        )],
    },
    Catalogued {
        name: "amber",
        from: "https://github.com/amber-lang/tree-sitter-amber",
        revision: "107c6d4a420fb0c5962b62ebd9347b7eb0015957",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/amber/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/amber/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/amber/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "astro",
        from: "https://github.com/virchau13/tree-sitter-astro",
        revision: "947e93089e60c66e681eba22283f4037841451e7",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/astro/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/astro/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "awk",
        from: "https://github.com/Beaglefoot/tree-sitter-awk",
        revision: "34bbdc7cce8e803096f47b625979e34c1be38127",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/awk/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/awk/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/awk/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "basic",
        from: "https://github.com/Ra77a3l3-jar/tree-sitter-basic",
        revision: "a98449c11d6c688b54c1ca132148a62d7e586a2a",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/basic/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/basic/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "bass",
        from: "https://github.com/vito/tree-sitter-bass",
        revision: "501133e260d768ed4e1fd7374912ed5c86d6fd90",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/bass/highlights.scm"),
        )],
    },
    Catalogued {
        name: "batch",
        from: "https://github.com/wharflab/tree-sitter-batch",
        revision: "5fc5f54267ef9a78e7a5319b80e092194252aabf",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/batch/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/batch/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/batch/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "beancount",
        from: "https://github.com/polarmutex/tree-sitter-beancount",
        revision: "429cff869513cf9e34a2cf604fbfaaedc467e809",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/beancount/highlights.scm"),
        )],
    },
    Catalogued {
        name: "bibtex",
        from: "https://github.com/latex-lsp/tree-sitter-bibtex",
        revision: "8d04ed27b3bc7929f14b7df9236797dab9f3fa66",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/bibtex/highlights.scm"),
        )],
    },
    Catalogued {
        name: "bicep",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-bicep",
        revision: "bff59884307c0ab009bd5e81afd9324b46a6c0f9",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/bicep/highlights.scm"),
        )],
    },
    Catalogued {
        name: "bitbake",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-bitbake",
        revision: "10bacac929ff36a1e8f4056503fe4f8717b21b94",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/bitbake/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/bitbake/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "blade",
        from: "https://github.com/EmranMR/tree-sitter-blade",
        revision: "5dbdcb0ccbe91e64b038b41545d3acc26c74907a",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/blade/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/blade/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/blade/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "blueprint",
        from: "https://gitlab.com/gabmus/tree-sitter-blueprint",
        revision: "355ef84ef8a958ac822117b652cf4d49bac16c79",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/blueprint/highlights.scm"),
        )],
    },
    Catalogued {
        name: "c-sharp",
        from: "https://github.com/tree-sitter/tree-sitter-c-sharp",
        revision: "cac6d5fb595f5811a076336682d5d595ac1c9e85",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/c-sharp/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/c-sharp/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/c-sharp/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "c3",
        from: "https://github.com/c3lang/tree-sitter-c3",
        revision: "15d3502510af0a6c888c663ec8d6aca8791216ce",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/c3/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/c3/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "cabal",
        from: "https://github.com/thomasvergne/tree-sitter-cabal",
        revision: "1762ded13e5351c0bc662a2273d523b80d314b4e",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/cabal/highlights.scm"),
        )],
    },
    Catalogued {
        name: "caddyfile",
        from: "https://github.com/caddyserver/tree-sitter-caddyfile",
        revision: "15437433b7deec0f0431fb4a5bedb64ecae01513",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/caddyfile/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/caddyfile/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/caddyfile/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "cairo",
        from: "https://github.com/starkware-libs/tree-sitter-cairo",
        revision: "4c6a25680546761b80a710ead1dd34e76c203125",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/cairo/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/cairo/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/cairo/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "capnp",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-capnp",
        revision: "7b0883c03e5edd34ef7bcf703194204299d7099f",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/capnp/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/capnp/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "cel",
        from: "https://github.com/bufbuild/tree-sitter-cel",
        revision: "9f2b65da14c216df53933748e489db0f11121464",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/cel/highlights.scm"),
        )],
    },
    Catalogued {
        name: "chuck",
        from: "https://github.com/tymbalodeon/tree-sitter-chuck",
        revision: "68fb7bdba480915d87177feaa5593a666c0bb602",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/chuck/highlights.scm"),
        )],
    },
    Catalogued {
        name: "circom",
        from: "https://github.com/Decurity/tree-sitter-circom",
        revision: "02150524228b1e6afef96949f2d6b7cc0aaf999e",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/circom/highlights.scm"),
        )],
    },
    Catalogued {
        name: "clarity",
        from: "https://github.com/xlittlerag/tree-sitter-clarity",
        revision: "1436da3946359fcd7ac2d81917aaa78ef1e01755",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/clarity/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/clarity/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "clojure",
        from: "https://github.com/sogaiu/tree-sitter-clojure",
        revision: "e43eff80d17cf34852dcd92ca5e6986d23a7040f",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/clojure/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/clojure/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/clojure/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "cmake",
        from: "https://github.com/uyha/tree-sitter-cmake",
        revision: "c7b2a71e7f8ecb167fad4c97227c838439280175",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/cmake/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/cmake/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/cmake/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "commonlisp",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-commonlisp",
        revision: "32323509b3d9fe96607d151c2da2c9009eb13a2f",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/commonlisp/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/commonlisp/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/commonlisp/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "concerto",
        from: "https://github.com/accordproject/concerto-tree-sitter",
        revision: "920ba23ea93af56b19dfc38fcddf80b3ddc62685",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/concerto/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/concerto/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "cpon",
        from: "https://github.com/fvacek/tree-sitter-cpon",
        revision: "0d01fcdae5a53191df5b1349f9bce053833270e7",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/cpon/highlights.scm"),
        )],
    },
    Catalogued {
        name: "crystal",
        from: "https://github.com/crystal-lang-tools/tree-sitter-crystal",
        revision: "50ca9e6fcfb16a2cbcad59203cfd8ad650e25c49",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/crystal/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/crystal/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/crystal/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "csv",
        from: "https://github.com/weartist/rainbow-csv-tree-sitter",
        revision: "d3dbf916446131417e4c2ea9eb8591b23b466d27",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/csv/highlights.scm"),
        )],
    },
    Catalogued {
        name: "cue",
        from: "https://github.com/eonpatapon/tree-sitter-cue",
        revision: "8a5f273bfa281c66354da562f2307c2d394b6c81",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/cue/highlights.scm"),
        )],
    },
    Catalogued {
        name: "cylc",
        from: "https://github.com/elliotfontaine/tree-sitter-cylc",
        revision: "6d1d81137112299324b526477ce1db989ab58fb8",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/cylc/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/cylc/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/cylc/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "cython",
        from: "https://github.com/b0o/tree-sitter-cython",
        revision: "62f44f5e7e41dde03c5f0a05f035e293bcf2bcf8",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/cython/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/cython/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "d",
        from: "https://github.com/gdamore/tree-sitter-d",
        revision: "8bcb13dbddf16ca44a42f8e98e8cf3d86b2b2e48",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/d/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/d/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/d/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "dbml",
        from: "https://github.com/dynamotn/tree-sitter-dbml",
        revision: "2e2fa5640268c33c3d3f27f7e676f631a9c68fd9",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/dbml/highlights.scm"),
        )],
    },
    Catalogued {
        name: "debian",
        from: "https://gitlab.com/MggMuggins/tree-sitter-debian",
        revision: "9b3f4b78c45aab8a2f25a5f9e7bbc00995bc3dde",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/debian/highlights.scm"),
        )],
    },
    Catalogued {
        name: "devicetree",
        from: "https://github.com/joelspadin/tree-sitter-devicetree",
        revision: "e78bf56f206cb47bee28a217423acb651e076848",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/devicetree/highlights.scm"),
        )],
    },
    Catalogued {
        name: "dhall",
        from: "https://github.com/jbellerb/tree-sitter-dhall",
        revision: "affb6ee38d629c9296749767ab832d69bb0d9ea8",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/dhall/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/dhall/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/dhall/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "djot",
        from: "https://github.com/treeman/tree-sitter-djot",
        revision: "759a61896ccb2200a4becec4443e768638a21d58",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/djot/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/djot/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "dockerfile",
        from: "https://github.com/camdencheek/tree-sitter-dockerfile",
        revision: "971acdd908568b4531b0ba28a445bf0bb720aba5",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/dockerfile/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/dockerfile/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/dockerfile/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "dot",
        from: "https://github.com/rydesun/tree-sitter-dot",
        revision: "917230743aa10f45a408fea2ddb54bbbf5fbe7b7",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/dot/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/dot/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "doxyfile",
        from: "https://github.com/tingerrr/tree-sitter-doxyfile/",
        revision: "18e44c6da639632a4e42264c7193df34be915f34",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/doxyfile/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/doxyfile/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/doxyfile/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "drools",
        from: "https://github.com/iByteABit256/tree-sitter-drools",
        revision: "f1404d2a3974dfcfd4193246e763edeeb4b399c1",
        subdirectory: "",
        queries: &[],
    },
    Catalogued {
        name: "dtd",
        from: "https://github.com/KMikeeU/tree-sitter-dtd",
        revision: "6116becb02a6b8e9588ef73d300a9ba4622e156f",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/dtd/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/dtd/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "dunstrc",
        from: "https://github.com/rotmh/tree-sitter-dunstrc",
        revision: "9cb9d5cc51cf5e2a47bb2a0e2f2e519ff11c1431",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/dunstrc/highlights.scm"),
        )],
    },
    Catalogued {
        name: "earthfile",
        from: "https://github.com/glehmann/tree-sitter-earthfile",
        revision: "dbfb970a59cd87b628d087eb8e3fbe19c8e20601",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/earthfile/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/earthfile/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/earthfile/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ebnf",
        from: "https://github.com/RubixDev/ebnf/",
        revision: "8e635b0b723c620774dfb8abf382a7f531894b40",
        subdirectory: "crates/tree-sitter-ebnf",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/ebnf/highlights.scm"),
        )],
    },
    Catalogued {
        name: "edoc",
        from: "https://github.com/the-mikedavis/tree-sitter-edoc",
        revision: "74774af7b45dd9cefbf9510328fc6ff2374afc50",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/edoc/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/edoc/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "eex",
        from: "https://github.com/connorlay/tree-sitter-eex",
        revision: "f742f2fe327463335e8671a87c0b9b396905d1d1",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/eex/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/eex/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "eiffel",
        from: "https://github.com/imustafin/tree-sitter-eiffel",
        revision: "d934fb44f1d22bb76be6b56a7b2425ab3b1daf8b",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/eiffel/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/eiffel/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "elisp",
        from: "https://github.com/Wilfred/tree-sitter-elisp",
        revision: "29b4e49275f4a947ce17c8533bc20a1f97768c70",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/elisp/highlights.scm"),
        )],
    },
    Catalogued {
        name: "elixir",
        from: "https://github.com/elixir-lang/tree-sitter-elixir",
        revision: "7937d3b4d65fa574163cfa59394515d3c1cf16f4",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/elixir/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/elixir/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/elixir/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "elm",
        from: "https://github.com/elm-tooling/tree-sitter-elm",
        revision: "6d9511c28181db66daee4e883f811f6251220943",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/elm/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/elm/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/elm/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "elvish",
        from: "https://github.com/ckafi/tree-sitter-elvish",
        revision: "e50787cadd3bc54f6d9c0704493a79078bb8a4e5",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/elvish/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/elvish/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "embedded-perl",
        from: "https://github.com/jobindex-open/tree-sitter-embedded-perl",
        revision: "5557a53f1f59a67cbd54c25bacd0c56d43158818",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/embedded-perl/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/embedded-perl/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "embedded-template",
        from: "https://github.com/tree-sitter/tree-sitter-embedded-template",
        revision: "5bce9d580d3b78f48e13e331f69dfa0abd4ff68b",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/embedded-template/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/embedded-template/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "erlang",
        from: "https://github.com/the-mikedavis/tree-sitter-erlang",
        revision: "d85b18e76962d6a3ba131bc5b514d77558e82762",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/erlang/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/erlang/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/erlang/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "esdl",
        from: "https://github.com/hongquan/tree-sitter-esdl",
        revision: "c824fe2bbbed6b29e50c694420aa2b377782f80a",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/esdl/highlights.scm"),
        )],
    },
    Catalogued {
        name: "fennel",
        from: "https://github.com/alexmozaidze/tree-sitter-fennel",
        revision: "3f0f6b24d599e92460b969aabc4f4c5a914d15a0",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/fennel/highlights.scm"),
        )],
    },
    Catalogued {
        name: "fga",
        from: "https://github.com/matoous/tree-sitter-fga",
        revision: "ce72d1c484ba133a18e966d67be66bce85695451",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/fga/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/fga/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/fga/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "fidl",
        from: "https://github.com/google/tree-sitter-fidl",
        revision: "0a8910f293268e27ff554357c229ba172b0eaed2",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/fidl/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/fidl/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "fish",
        from: "https://github.com/ram02z/tree-sitter-fish",
        revision: "f435b0bd772578c70e5d158b85267bb886316f88",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/fish/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/fish/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/fish/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "flatbuffers",
        from: "https://github.com/yuanchenxi95/tree-sitter-flatbuffers",
        revision: "95e6f9ef101ea97e870bf6eebc0bd1fdfbaf5490",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/flatbuffers/highlights.scm"),
        )],
    },
    Catalogued {
        name: "forth",
        from: "https://github.com/alexanderbrevig/tree-sitter-forth",
        revision: "360ef13f8c609ec6d2e80782af69958b84e36cd0",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/forth/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/forth/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "fortran",
        from: "https://github.com/stadelmanma/tree-sitter-fortran",
        revision: "2880b7aab4fb7cc618de1ef3d4c6d93b2396c031",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/fortran/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/fortran/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "freebasic",
        from: "https://github.com/Ra77a3l3-jar/tree-sitter-freebasic",
        revision: "dbf696adb4c0b9c020074e75043c90592981ee7f",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/freebasic/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/freebasic/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "fsharp",
        from: "https://github.com/ionide/tree-sitter-fsharp",
        revision: "cfc12456941da47b64b7a3994f8dccdc9fe7d2c9",
        subdirectory: "fsharp",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/fsharp/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/fsharp/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "gas",
        from: "https://github.com/sirius94/tree-sitter-gas",
        revision: "5d6c0a0b4d7b6f35913906ba922fe38064a9bede",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/gas/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/gas/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/gas/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "gdscript",
        from: "https://github.com/PrestonKnopp/tree-sitter-gdscript",
        revision: "1f1e782fe2600f50ae57b53876505b8282388d77",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/gdscript/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/gdscript/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/gdscript/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "gemini",
        from: "https://git.sr.ht/~nbsp/tree-sitter-gemini",
        revision: "3cc5e4bdf572d5df4277fc2e54d6299bd59a54b3",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/gemini/highlights.scm"),
        )],
    },
    Catalogued {
        name: "gherkin",
        from: "https://github.com/SamyAB/tree-sitter-gherkin",
        revision: "43873ee8de16476635b48d52c46f5b6407cb5c09",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/gherkin/highlights.scm"),
        )],
    },
    Catalogued {
        name: "ghostty",
        from: "https://github.com/bezhermoso/tree-sitter-ghostty",
        revision: "4a0fd2ae492c6bbfd13a134067ee4258f0e0f189",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ghostty/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/ghostty/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "git-config",
        from: "https://github.com/the-mikedavis/tree-sitter-git-config",
        revision: "0fbc9f99d5a28865f9de8427fb0672d66f9d83a5",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/git-config/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/git-config/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/git-config/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "git-rebase",
        from: "https://github.com/the-mikedavis/tree-sitter-git-rebase",
        revision: "32686d6b72980b36f876ae2d07719c9c3ed154e2",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/git-rebase/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/git-rebase/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "gitattributes",
        from: "https://github.com/mtoohey31/tree-sitter-gitattributes",
        revision: "3dd50808e3096f93dccd5e9dc7dc3dba2eb12dc4",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/gitattributes/highlights.scm"),
        )],
    },
    Catalogued {
        name: "gitignore",
        from: "https://github.com/shunsambongi/tree-sitter-gitignore",
        revision: "f4685bf11ac466dd278449bcfe5fd014e94aa504",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/gitignore/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/gitignore/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "gleam",
        from: "https://github.com/gleam-lang/tree-sitter-gleam",
        revision: "c610c282ef73f830d80c1f0999dce8e83f024ef5",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/gleam/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/gleam/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/gleam/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "glimmer",
        from: "https://github.com/ember-tooling/tree-sitter-glimmer",
        revision: "88af85568bde3b91acb5d4c352ed094d0c1f9d84",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/glimmer/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/glimmer/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "glimmer-javascript",
        from: "https://github.com/ember-tooling/tree-sitter-glimmer-javascript",
        revision: "d9cf7a2f1dad3c6b660148eaf77e955d418fdb8b",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/glimmer-javascript/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/glimmer-javascript/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/glimmer-javascript/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "glimmer-typescript",
        from: "https://github.com/ember-tooling/tree-sitter-glimmer-typescript",
        revision: "12d98944c1d5077b957cbdb90d663a7c4d50118c",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/glimmer-typescript/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/glimmer-typescript/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/glimmer-typescript/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "glsl",
        from: "https://github.com/theHamsta/tree-sitter-glsl",
        revision: "24a6c8ef698e4480fecf8340d771fbcb5de8fbb4",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/glsl/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/glsl/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/glsl/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "gn",
        from: "https://github.com/willcassella/tree-sitter-gn",
        revision: "fbaa7b3d52b958e3ac06e15416e1785138bde063",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/gn/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/gn/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "gnuplot",
        from: "https://codeberg.org/maribu/tree-sitter-gnuplot",
        revision: "21a3a3929facb964b3592daeb69119294ff84cf2",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/gnuplot/highlights.scm"),
        )],
    },
    Catalogued {
        name: "go-format-string",
        from: "https://codeberg.org/kpbaks/tree-sitter-go-format-string",
        revision: "06587ea641155db638f46a32c959d68796cd36bb",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/go-format-string/highlights.scm"),
        )],
    },
    Catalogued {
        name: "godot-resource",
        from: "https://github.com/PrestonKnopp/tree-sitter-godot-resource",
        revision: "2ffb90de47417018651fc3b970e5f6b67214dc9d",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/godot-resource/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/godot-resource/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/godot-resource/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "gotmpl",
        from: "https://github.com/ngalaiko/tree-sitter-go-template",
        revision: "aa71f63de226c5592dfbfc1f29949522d7c95fac",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/gotmpl/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/gotmpl/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "gpr",
        from: "https://github.com/brownts/tree-sitter-gpr",
        revision: "cea857d3c18d1385d1f5b66cd09ea1e44173945c",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/gpr/highlights.scm"),
        )],
    },
    Catalogued {
        name: "graphql",
        from: "https://github.com/bkegley/tree-sitter-graphql",
        revision: "5e66e961eee421786bdda8495ed1db045e06b5fe",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/graphql/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/graphql/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/graphql/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "gren",
        from: "https://github.com/MaeBrooks/tree-sitter-gren",
        revision: "76554f4f2339f5a24eed19c58f2079b51c694152",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/gren/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/gren/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "groovy",
        from: "https://github.com/murtaza64/tree-sitter-groovy",
        revision: "235009aad0f580211fc12014bb0846c3910130c1",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/groovy/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/groovy/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "hare",
        from: "https://git.sr.ht/~ecs/tree-sitter-hare",
        revision: "07035a248943575444aa0b893ffe306e1444c0ab",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/hare/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/hare/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/hare/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "haskell",
        from: "https://github.com/tree-sitter/tree-sitter-haskell",
        revision: "97288e585b0bd44199720280d067fa35bacd81ff",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/haskell/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/haskell/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/haskell/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "haskell-literate",
        from: "https://github.com/LaurentRDC/tree-sitter-haskell-literate",
        revision: "8ad7bd1b1595f4cc1a4ccc775d4a3c460f43a596",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/haskell-literate/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/haskell-literate/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "haskell-persistent",
        from: "https://github.com/MercuryTechnologies/tree-sitter-haskell-persistent",
        revision: "58a6ccfd56d9f1de8fb9f77e6c42151f8f0d0f3d",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/haskell-persistent/highlights.scm"),
        )],
    },
    Catalogued {
        name: "haxe",
        from: "https://github.com/vantreeseba/tree-sitter-haxe",
        revision: "f2a2394d9ca7a6099f78d8b0d178530e7c9a8e26",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/haxe/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/haxe/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "hcl",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-hcl",
        revision: "64ad62785d442eb4d45df3a1764962dafd5bc98b",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/hcl/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/hcl/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/hcl/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "hdl",
        from: "https://github.com/quantonganh/tree-sitter-hdl",
        revision: "2199fdf1d302100a53002ea2cf540999119836a0",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/hdl/highlights.scm"),
        )],
    },
    Catalogued {
        name: "heex",
        from: "https://github.com/phoenixframework/tree-sitter-heex",
        revision: "f6b83f305a755cd49cf5f6a66b2b789be93dc7b9",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/heex/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/heex/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/heex/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "hocon",
        from: "https://github.com/antosha417/tree-sitter-hocon",
        revision: "c390f10519ae69fdb03b3e5764f5592fb6924bcc",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/hocon/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/hocon/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "hoon",
        from: "https://github.com/urbit-pilled/tree-sitter-hoon",
        revision: "1545137aadcc63660c47db9ad98d02fa602655d0",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/hoon/highlights.scm"),
        )],
    },
    Catalogued {
        name: "hosts",
        from: "https://github.com/ath3/tree-sitter-hosts",
        revision: "301b9379ce7dfc8bdbe2c2699a6887dcb73953f9",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/hosts/highlights.scm"),
        )],
    },
    Catalogued {
        name: "html",
        from: "https://github.com/tree-sitter/tree-sitter-html",
        revision: "73a3947324f6efddf9e17c0ea58d454843590cc0",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/html/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/html/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/html/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "htmldjango",
        from: "https://github.com/interdependence/tree-sitter-htmldjango",
        revision: "a10318892603d9a0b925df7cc7771a840304b997",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/htmldjango/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/htmldjango/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "hurl",
        from: "https://github.com/pfeiferj/tree-sitter-hurl",
        revision: "597efbd7ce9a814bb058f48eabd055b1d1e12145",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/hurl/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/hurl/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/hurl/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "hyprlang",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-hyprlang",
        revision: "27af9b74acf89fa6bed4fb8cb8631994fcb2e6f3",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/hyprlang/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/hyprlang/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "idris",
        from: "https://github.com/kayhide/tree-sitter-idris",
        revision: "5104c80fda9cb767f8d8000452c38ddf09ecb382",
        subdirectory: "",
        queries: &[],
    },
    Catalogued {
        name: "iex",
        from: "https://github.com/elixir-lang/tree-sitter-iex",
        revision: "39f20bb51f502e32058684e893c0c0b00bb2332c",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/iex/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/iex/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ini",
        from: "https://github.com/justinmk/tree-sitter-ini",
        revision: "e4018b5176132b4f3c5d6e61cea383f42288d0f5",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ini/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/ini/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ink",
        from: "https://github.com/wldmr/tree-sitter-ink",
        revision: "632072bab485ab4c705c39cb9aae9eaeac6893ba",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ink/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/ink/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "inko",
        from: "https://github.com/inko-lang/tree-sitter-inko",
        revision: "f58a87ac4dc6a7955c64c9e4408fbd693e804686",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/inko/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/inko/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/inko/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "janet-simple",
        from: "https://github.com/sogaiu/tree-sitter-janet-simple",
        revision: "3c1bdcfff374138da03a1db25c75efce623910fe",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/janet-simple/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/janet-simple/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "java",
        from: "https://github.com/tree-sitter/tree-sitter-java",
        revision: "e10607b45ff745f5f876bfa3e94fbcc6b44bdc11",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/java/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/java/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/java/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "jinja2",
        from: "https://github.com/varpeti/tree-sitter-jinja2",
        revision: "a533cd3c33aea6acb0f9bf9a56f35dcfe6a8eb53",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/jinja2/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/jinja2/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "jjdescription",
        from: "https://github.com/kareigu/tree-sitter-jjdescription",
        revision: "1613b8c85b6ead48464d73668f39910dcbb41911",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/jjdescription/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/jjdescription/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "jjrevset",
        from: "https://github.com/bryceberger/tree-sitter-jjrevset",
        revision: "d9af23944b884ec528b505f41d81923bb3136a51",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/jjrevset/highlights.scm"),
        )],
    },
    Catalogued {
        name: "jjtemplate",
        from: "https://github.com/bryceberger/tree-sitter-jjtemplate",
        revision: "4313eda8ac31c60e550e3ad5841b100a0a686715",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/jjtemplate/highlights.scm"),
        )],
    },
    Catalogued {
        name: "jq",
        from: "https://github.com/flurie/tree-sitter-jq",
        revision: "13990f530e8e6709b7978503da9bc8701d366791",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/jq/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/jq/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/jq/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "json5",
        from: "https://github.com/Joakker/tree-sitter-json5",
        revision: "248b8564567087d7866be76569b182f6dd7e14e9",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/json5/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/json5/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/json5/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "jsonnet",
        from: "https://github.com/sourcegraph/tree-sitter-jsonnet",
        revision: "ddd075f1939aed8147b7aa67f042eda3fce22790",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/jsonnet/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/jsonnet/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "julia",
        from: "https://github.com/tree-sitter/tree-sitter-julia",
        revision: "e0f9dcd180fdcfcfa8d79a3531e11d99e79321d3",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/julia/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/julia/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/julia/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "just",
        from: "https://github.com/poliorcetics/tree-sitter-just",
        revision: "00859eebfb774d371af174ea1e582d46e697b469",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/just/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/just/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/just/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "kcl",
        from: "https://github.com/KittyCAD/tree-sitter-kcl",
        revision: "8905e0bdbf5870b50bc3f24345f1af27746f42e8",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/kcl/highlights.scm"),
        )],
    },
    Catalogued {
        name: "kconfig",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-kconfig",
        revision: "9ac99fe4c0c27a35dc6f757cef534c646e944881",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/kconfig/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/kconfig/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "kdl",
        from: "https://github.com/amaanq/tree-sitter-kdl",
        revision: "b37e3d58e5c5cf8d739b315d6114e02d42e66664",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/kdl/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/kdl/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/kdl/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "klog",
        from: "https://github.com/Ansimorph/tree-sitter-klog/",
        revision: "0b215fe75bdeb8368546e3cee36aca8c19212d06",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/klog/highlights.scm"),
        )],
    },
    Catalogued {
        name: "koka",
        from: "https://github.com/koka-community/tree-sitter-koka",
        revision: "fd3b482274d6988349ba810ea5740e29153b1baf",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/koka/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/koka/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "kotlin",
        from: "https://github.com/fwcd/tree-sitter-kotlin",
        revision: "f66d2908542e93c0204c6c241f794afe4e9cd5d1",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/kotlin/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/kotlin/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/kotlin/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "koto",
        from: "https://github.com/koto-lang/tree-sitter-koto",
        revision: "633744bca404ae4edb961a3c2d7bc947a987afa4",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/koto/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/koto/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/koto/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "latex",
        from: "https://github.com/latex-lsp/tree-sitter-latex",
        revision: "8c75e93cd08ccb7ce1ccab22c1fbd6360e3bcea6",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/latex/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/latex/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/latex/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ld",
        from: "https://github.com/mtoohey31/tree-sitter-ld",
        revision: "0e9695ae0ede47b8744a8e2ad44d4d40c5d4e4c9",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ld/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/ld/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ldif",
        from: "https://github.com/kepet19/tree-sitter-ldif",
        revision: "0a917207f65ba3e3acfa9cda16142ee39c4c1aaa",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/ldif/highlights.scm"),
        )],
    },
    Catalogued {
        name: "lean",
        from: "https://github.com/Julian/tree-sitter-lean",
        revision: "d98426109258b266e1e92358c5f11716d2e8f638",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/lean/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/lean/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ledger",
        from: "https://github.com/cbarrete/tree-sitter-ledger",
        revision: "1f864fb2bf6a87fe1b48545cc6adc6d23090adf7",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ledger/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/ledger/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "less",
        from: "https://github.com/jimliang/tree-sitter-less",
        revision: "e5ae6245f841b5778c79ac93b28fa4f56b679c5d",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/less/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/less/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "llvm",
        from: "https://github.com/benwilliamgraham/tree-sitter-llvm",
        revision: "c14cb839003348692158b845db9edda201374548",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/llvm/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/llvm/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/llvm/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "llvm-mir",
        from: "https://github.com/Flakebi/tree-sitter-llvm-mir",
        revision: "d166ff8c5950f80b0a476956e7a0ad2f27c12505",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/llvm-mir/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/llvm-mir/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/llvm-mir/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "log",
        from: "https://github.com/Tudyx/tree-sitter-log",
        revision: "62cfe307e942af3417171243b599cc7deac5eab9",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/log/highlights.scm"),
        )],
    },
    Catalogued {
        name: "lpf",
        from: "https://gitlab.com/TheZoq2/tree-sitter-lpf",
        revision: "db7372e60c722ca7f12ab359e57e6bf7611ab126",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/lpf/highlights.scm"),
        )],
    },
    Catalogued {
        name: "lua",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-lua",
        revision: "10fe0054734eec83049514ea2e718b2a56acd0c9",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/lua/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/lua/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/lua/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "lua-format-string",
        from: "https://codeberg.org/kpbaks/tree-sitter-lua-format-string",
        revision: "b667c8cab109df307e1b4d56b0b43f5c4a353533",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/lua-format-string/highlights.scm"),
        )],
    },
    Catalogued {
        name: "luap",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-luap",
        revision: "c134aaec6acf4fa95fe4aa0dc9aba3eacdbbe55a",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/luap/highlights.scm"),
        )],
    },
    Catalogued {
        name: "luau",
        from: "https://github.com/polychromatist/tree-sitter-luau",
        revision: "ec187cafba510cddac265329ca7831ec6f3b9955",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/luau/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/luau/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/luau/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "mail",
        from: "https://codeberg.org/ficd/tree-sitter-mail",
        revision: "5eddbfdbec4c893182c79047499901c196332e78",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/mail/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/mail/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "make",
        from: "https://github.com/alemuller/tree-sitter-make",
        revision: "a4b9187417d6be349ee5fd4b6e77b4172c6827dd",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/make/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/make/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "markdoc",
        from: "https://github.com/markdoc-extra/tree-sitter-markdoc",
        revision: "e4211fe541a13350275e4684de79adfebe9a91f8",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/markdoc/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/markdoc/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "matlab",
        from: "https://github.com/acristoffers/tree-sitter-matlab",
        revision: "c2390a59016f74e7d5f75ef09510768b4f30217e",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/matlab/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/matlab/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/matlab/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "mermaid",
        from: "https://github.com/monaqa/tree-sitter-mermaid",
        revision: "d787c66276e7e95899230539f556e8b83ee16f6d",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/mermaid/highlights.scm"),
        )],
    },
    Catalogued {
        name: "meson",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-meson",
        revision: "c84f3540624b81fc44067030afce2ff78d6ede05",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/meson/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/meson/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "metamath",
        from: "https://git.sr.ht/~m4dh0rs3/tree-sitter-metamath",
        revision: "d6a57b0ddb4feba4a88f8cbb2f497b718e0c5c1d",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/metamath/highlights.scm"),
        )],
    },
    Catalogued {
        name: "mojo",
        from: "https://github.com/lsh/tree-sitter-mojo",
        revision: "3d7c53b8038f9ebbb57cd2e61296180aa5c1cf64",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/mojo/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/mojo/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/mojo/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "moonbit",
        from: "https://github.com/moonbitlang/tree-sitter-moonbit",
        revision: "36191d7fe4ec4298c8c1f251af6a82939f8e9a67",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/moonbit/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/moonbit/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/moonbit/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "move",
        from: "https://github.com/tzakian/tree-sitter-move",
        revision: "8bc0d1692caa8763fef54d48068238d9bf3c0264",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/move/highlights.scm"),
        )],
    },
    Catalogued {
        name: "nasm",
        from: "https://github.com/naclsn/tree-sitter-nasm",
        revision: "570f3d7be01fffc751237f4cfcf52d04e20532d1",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/nasm/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/nasm/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/nasm/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "nearley",
        from: "https://github.com/mi2ebi/tree-sitter-nearley",
        revision: "12d01113e194c8e83f6341aab8c2a5f21db9cac9",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/nearley/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/nearley/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "nginx",
        from: "https://gitlab.com/joncoole/tree-sitter-nginx",
        revision: "f6d13cf6281b25f2ce342a49a41a10a0381e00f0",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/nginx/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/nginx/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "nickel",
        from: "https://github.com/nickel-lang/tree-sitter-nickel",
        revision: "88d836a24b3b11c8720874a1a9286b8ae838d30a",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/nickel/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/nickel/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "nim",
        from: "https://github.com/alaviss/tree-sitter-nim",
        revision: "c5f0ce3b65222f5dbb1a12f9fe894524881ad590",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/nim/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/nim/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/nim/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "nix",
        from: "https://github.com/numtide/tree-sitter-nix",
        revision: "70f34e95e30b7ebcc40815d4385d68576c4a15cd",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/nix/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/nix/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/nix/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "nu",
        from: "https://github.com/nushell/tree-sitter-nu",
        revision: "cc4624fbc6ec3563d98fbe8f215a8b8e10b16f32",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/nu/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/nu/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/nu/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ocaml",
        from: "https://github.com/tree-sitter/tree-sitter-ocaml",
        revision: "59e2b9f63526db8b95cf59dde6b2402ec2e48b52",
        subdirectory: "grammars/ocaml",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ocaml/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/ocaml/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/ocaml/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ocaml-interface",
        from: "https://github.com/tree-sitter/tree-sitter-ocaml",
        revision: "59e2b9f63526db8b95cf59dde6b2402ec2e48b52",
        subdirectory: "grammars/interface",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ocaml-interface/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/ocaml-interface/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "odin",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-odin",
        revision: "6c6b07e354a52f8f2a9bc776cbc262a74e74fd26",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/odin/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/odin/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/odin/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ohm",
        from: "https://github.com/novusnota/tree-sitter-ohm",
        revision: "a1de3e748a185a335b446613aaeff1eb10e83cdf",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ohm/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/ohm/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/ohm/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "opencl",
        from: "https://github.com/lefp/tree-sitter-opencl",
        revision: "8e1d24a57066b3cd1bb9685bbc1ca9de5c1b78fb",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/opencl/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/opencl/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/opencl/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "openscad",
        from: "https://github.com/openscad/tree-sitter-openscad",
        revision: "4c36a4fb569688c97cfa28090031e039a6079244",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/openscad/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/openscad/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "org",
        from: "https://github.com/milisims/tree-sitter-org",
        revision: "698bb1a34331e68f83fc24bdd1b6f97016bb30de",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/org/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/org/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "p",
        from: "https://github.com/battesonb/tree-sitter-p",
        revision: "701dcc1c72f425f78bc128d2b8031686a60ae058",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/p/highlights.scm"),
        )],
    },
    Catalogued {
        name: "pascal",
        from: "https://github.com/Isopod/tree-sitter-pascal",
        revision: "042119eca2e18a60e56317fb06ee3ba5c32cb447",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/pascal/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/pascal/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/pascal/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "passwd",
        from: "https://github.com/ath3/tree-sitter-passwd",
        revision: "20239395eacdc2e0923a7e5683ad3605aee7b716",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/passwd/highlights.scm"),
        )],
    },
    Catalogued {
        name: "pem",
        from: "https://github.com/mtoohey31/tree-sitter-pem",
        revision: "62842ea106ff66876f9af4cccdf87913d1ed912e",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/pem/highlights.scm"),
        )],
    },
    Catalogued {
        name: "penrose",
        from: "https://github.com/klukaszek/tree-sitter-penrose",
        revision: "d9368ff7f743b2ac2145a3342db13b1ad950cba5",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/penrose/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/penrose/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/penrose/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "perl",
        from: "https://github.com/tree-sitter-perl/tree-sitter-perl",
        revision: "72a08a496a23212f23802490ef6f4700d68cfd0e",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/perl/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/perl/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/perl/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "pest",
        from: "https://github.com/pest-parser/tree-sitter-pest",
        revision: "c19629a0c50e6ca2485c3b154b1dde841a08d169",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/pest/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/pest/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/pest/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "php",
        from: "https://github.com/tree-sitter/tree-sitter-php",
        revision: "3f2465c217d0a966d41e584b42d75522f2a3149e",
        subdirectory: "php",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/php/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/php/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/php/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "php-only",
        from: "https://github.com/tree-sitter/tree-sitter-php",
        revision: "3f2465c217d0a966d41e584b42d75522f2a3149e",
        subdirectory: "php_only",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/php-only/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/php-only/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "picat",
        from: "https://github.com/dlr-ft/tree-sitter-picat",
        revision: "ecb6b07d280f2cef8214bc4b999ad83ac1d9205c",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/picat/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/picat/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "pkl",
        from: "https://github.com/apple/tree-sitter-pkl",
        revision: "c03f04a313b712f8ab00a2d862c10b37318699ae",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/pkl/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/pkl/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "po",
        from: "https://github.com/erasin/tree-sitter-po",
        revision: "417cee9abb2053ed26b19e7de972398f2da9b29e",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/po/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/po/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "pod",
        from: "https://github.com/tree-sitter-perl/tree-sitter-pod",
        revision: "cd1931314beafeebc957964c65802961e283411e",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/pod/highlights.scm"),
        )],
    },
    Catalogued {
        name: "ponylang",
        from: "https://github.com/mfelsche/tree-sitter-ponylang",
        revision: "ef66b151bc2604f431b5668fcec4747db4290e11",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ponylang/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/ponylang/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "powershell",
        from: "https://github.com/airbus-cert/tree-sitter-powershell",
        revision: "c9316be0faca5d5b9fd3b57350de650755f42dc0",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/powershell/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/powershell/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "prisma",
        from: "https://github.com/victorhqc/tree-sitter-prisma",
        revision: "eca2596a355b1a9952b4f80f8f9caed300a272b5",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/prisma/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/prisma/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "prolog",
        from: "https://codeberg.org/foxy/tree-sitter-prolog",
        revision: "d8d415f6a1cf80ca138524bcc395810b176d40fa",
        subdirectory: "grammars/prolog",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/prolog/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/prolog/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "properties",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-properties",
        revision: "6310671b24d4e04b803577b1c675d765cbd5773b",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/properties/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/properties/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/properties/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "proto",
        from: "https://github.com/sdoerner/tree-sitter-proto",
        revision: "35a6a3b543e418b7037328261f40e912c767c598",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/proto/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/proto/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/proto/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "proverif",
        from: "https://codeberg.org/maribu/tree-sitter-proverif",
        revision: "7741807092c4009c1fe4c3648da60ca72b1b80f1",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/proverif/highlights.scm"),
        )],
    },
    Catalogued {
        name: "prql",
        from: "https://github.com/PRQL/tree-sitter-prql",
        revision: "09e158cd3650581c0af4c49c2e5b10c4834c8646",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/prql/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/prql/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ptx",
        from: "https://codeberg.org/jer-gremlin/tree-sitter-ptx",
        revision: "3dfa6758d4c15832d051f933101992b9e01d6611",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/ptx/highlights.scm"),
        )],
    },
    Catalogued {
        name: "pug",
        from: "https://github.com/zealot128/tree-sitter-pug",
        revision: "13e9195370172c86a8b88184cc358b23b677cc46",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/pug/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/pug/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "puppet",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-puppet",
        revision: "15f192929b7d317f5914de2b4accd37b349182a6",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/puppet/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/puppet/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "purescript",
        from: "https://github.com/postsolar/tree-sitter-purescript",
        revision: "f541f95ffd6852fbbe88636317c613285bc105af",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/purescript/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/purescript/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/purescript/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ql",
        from: "https://github.com/tree-sitter/tree-sitter-ql",
        revision: "1fd627a4e8bff8c24c11987474bd33112bead857",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ql/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/ql/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "qmljs",
        from: "https://github.com/yuja/tree-sitter-qmljs",
        revision: "de96ed62abded51fcdfcbeaaa120e0dd0d20c697",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/qmljs/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/qmljs/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/qmljs/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "query",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-query",
        revision: "a6674e279b14958625d7a530cabe06119c7a1532",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/query/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/query/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "quint",
        from: "https://github.com/gruhn/tree-sitter-quint",
        revision: "eebbd01edfeff6404778c92efe5554e42e506a18",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/quint/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/quint/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "r",
        from: "https://github.com/r-lib/tree-sitter-r",
        revision: "0e6ef7741712c09dc3ee6e81c42e919820cc65ef",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/r/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/r/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/r/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "rego",
        from: "https://github.com/FallenAngel97/tree-sitter-rego",
        revision: "ddd39af81fe8b0288102a7cb97959dfce723e0f3",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/rego/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/rego/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "requirements",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-requirements",
        revision: "2c3bb291f497258ba417d052faa14a2dfee6d401",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/requirements/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/requirements/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "rescript",
        from: "https://github.com/rescript-lang/tree-sitter-rescript",
        revision: "5e2a44a9d886b0a509f5bfd0437d33b4871fbac5",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/rescript/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/rescript/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/rescript/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ripple",
        from: "https://github.com/Ripple-TS/ripple",
        revision: "49762f0a63de0d1845fcd2e6632639c095995336",
        subdirectory: "packages/tree-sitter",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ripple/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/ripple/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "robot",
        from: "https://github.com/Hubro/tree-sitter-robot",
        revision: "93c48ca74274a60688a3beda7f6c8ae3145efce7",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/robot/highlights.scm"),
        )],
    },
    Catalogued {
        name: "robots-txt",
        from: "https://github.com/opa-oz/tree-sitter-robots-txt",
        revision: "0c066107e3548de79316a6a4ec771e2f7cf7c468",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/robots-txt/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/robots-txt/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/robots-txt/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ron",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-ron",
        revision: "78938553b93075e638035f624973083451b29055",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ron/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/ron/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "rpmspec",
        from: "https://gitlab.com/cryptomilk/tree-sitter-rpmspec",
        revision: "d0275cd1316d9b7a2e0fae028ce95a5a18741e1d",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/rpmspec/highlights.scm"),
        )],
    },
    Catalogued {
        name: "rshtml",
        from: "https://github.com/rshtml/tree-sitter-rshtml",
        revision: "a1499c58d4692ec5bc0faed790b4e90ab0fb8996",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/rshtml/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/rshtml/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/rshtml/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "rst",
        from: "https://github.com/stsewd/tree-sitter-rst",
        revision: "6322f2629f29d8b442f4ca897904d407672ebb78",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/rst/highlights.scm"),
        )],
    },
    Catalogued {
        name: "ruby",
        from: "https://github.com/tree-sitter/tree-sitter-ruby",
        revision: "ad907a69da0c8a4f7a943a7fe012712208da6dee",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/ruby/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/ruby/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/ruby/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "rust-format-args",
        from: "https://github.com/nik-rev/tree-sitter-rust-format-args",
        revision: "84ffe550e261cf5ea40a0ec31849ba2443bae99f",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/rust-format-args/highlights.scm"),
        )],
    },
    Catalogued {
        name: "scala",
        from: "https://github.com/tree-sitter/tree-sitter-scala",
        revision: "4d081d98670ff6e98ca42c085294fc75eec15e1d",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/scala/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/scala/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/scala/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "scfg",
        from: "https://github.com/rockorager/tree-sitter-scfg",
        revision: "d850fd470445d73de318a21d734d1e09e29b773c",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/scfg/highlights.scm"),
        )],
    },
    Catalogued {
        name: "scss",
        from: "https://github.com/serenadeai/tree-sitter-scss",
        revision: "c478c6868648eff49eb04a4df90d703dc45b312a",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/scss/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/scss/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "sgf",
        from: "https://github.com/lykahb/tree-sitter-sgf",
        revision: "b7e0fb713b29495722e056fdc3dc4f889f6d6ed2",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/sgf/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/sgf/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "shellcheckrc",
        from: "https://codeberg.org/kpbaks/tree-sitter-shellcheckrc",
        revision: "ad3da4e8f7fd72dcc5e93a6b89822c59a7cd10ff",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/shellcheckrc/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/shellcheckrc/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/shellcheckrc/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "slang",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-slang",
        revision: "327b1b821c255867a4fb724c8eee48887e3d014b",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/slang/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/slang/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/slang/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "slint",
        from: "https://github.com/slint-ui/tree-sitter-slint",
        revision: "f94f96ce093ec153f037228ac2fac5f1a3cd9ac6",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/slint/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/slint/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/slint/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "slisp",
        from: "https://git.sr.ht/~xguerin/tree-sitter-slisp",
        revision: "e14f62169145d9661c1ab16790f527770d157bb8",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/slisp/highlights.scm"),
        )],
    },
    Catalogued {
        name: "smali",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-smali",
        revision: "fdfa6a1febc43c7467aa7e937b87b607956f2346",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/smali/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/smali/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "smithy",
        from: "https://github.com/indoorvivants/tree-sitter-smithy",
        revision: "ec4fe14586f2b0a1bc65d6db17f8d8acd8a90433",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/smithy/highlights.scm"),
        )],
    },
    Catalogued {
        name: "sml",
        from: "https://github.com/Giorbo/tree-sitter-sml",
        revision: "bd4055d5554614520d4a0706b34dc0c317c6b608",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/sml/highlights.scm"),
        )],
    },
    Catalogued {
        name: "snakemake",
        from: "https://github.com/osthomas/tree-sitter-snakemake",
        revision: "e909815acdbe37e69440261ebb1091ed52e1dec6",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/snakemake/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/snakemake/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "solidity",
        from: "https://github.com/JoranHonig/tree-sitter-solidity",
        revision: "048fe686cb1fde267243739b8bdbec8fc3a55272",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/solidity/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/solidity/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "sourcepawn",
        from: "https://github.com/nilshelmig/tree-sitter-sourcepawn",
        revision: "5a8fdd446b516c81e218245c12129c6ad4bccfa2",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/sourcepawn/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/sourcepawn/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/sourcepawn/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "spade",
        from: "https://codeberg.org/spade-lang/tree-sitter-spade",
        revision: "4eb2fc0173e48564421721f8e4f25a0fde89ac70",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/spade/highlights.scm"),
        )],
    },
    Catalogued {
        name: "spicedb",
        from: "https://github.com/jzelinskie/tree-sitter-spicedb",
        revision: "a4e4645651f86d6684c15dfa9931b7841dc52a66",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/spicedb/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/spicedb/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "sql",
        from: "https://github.com/DerekStride/tree-sitter-sql",
        revision: "851e9cb257ba7c66cc8c14214a31c44d2f1e954e",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/sql/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/sql/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ssh_client_config",
        from: "https://github.com/metio/tree-sitter-ssh-client-config",
        revision: "4abd07dc3884124d60e37e1f2dd98a1676859ae0",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/ssh_client_config/highlights.scm"),
        )],
    },
    Catalogued {
        name: "strace",
        from: "https://github.com/sigmaSd/tree-sitter-strace",
        revision: "2b18fdf9a01e7ec292cc6006724942c81beb7fd5",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/strace/highlights.scm"),
        )],
    },
    Catalogued {
        name: "strictdoc",
        from: "https://github.com/manueldiagostino/tree-sitter-strictdoc",
        revision: "bba07bd4d41835e3e5f456a9603ce601b1be1937",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/strictdoc/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/strictdoc/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "styx",
        from: "https://github.com/bearcove/styx",
        revision: "51feb2a67f211e806e5e2764bc5c06738a6c40d7",
        subdirectory: "crates/tree-sitter-styx",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/styx/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/styx/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/styx/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "supercollider",
        from: "https://github.com/madskjeldgaard/tree-sitter-supercollider",
        revision: "3b35bd0fded4423c8fb30e9585c7bacbcd0e8095",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/supercollider/highlights.scm"),
        )],
    },
    Catalogued {
        name: "svelte",
        from: "https://github.com/themixednuts/tree-sitter-htmlx",
        revision: "c9b9cc35709fff494a3a9e41cd9471b633649e45",
        subdirectory: "crates/tree-sitter-svelte",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/svelte/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/svelte/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/svelte/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "sway",
        from: "https://github.com/FuelLabs/tree-sitter-sway",
        revision: "e491a005ee1d310f4c138bf215afd44cfebf959c",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/sway/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/sway/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/sway/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "swift",
        from: "https://github.com/alex-pinkus/tree-sitter-swift",
        revision: "7b7909f2f6b9414be0958275f4c8e5d69c3bca43",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/swift/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/swift/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/swift/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "systemverilog",
        from: "https://github.com/gmlarumbe/tree-sitter-systemverilog",
        revision: "5f7a4121ef40e8d38317833968fe861fd6913d28",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/systemverilog/highlights.scm"),
        )],
    },
    Catalogued {
        name: "t32",
        from: "https://gitlab.com/xasc/tree-sitter-t32",
        revision: "6da5e3cbabd376b566d04282005e52ffe67ef74a",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/t32/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/t32/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "tablegen",
        from: "https://github.com/Flakebi/tree-sitter-tablegen",
        revision: "3e9c4822ab5cdcccf4f8aa9dcd42117f736d51d9",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/tablegen/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/tablegen/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/tablegen/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "tact",
        from: "https://github.com/tact-lang/tree-sitter-tact",
        revision: "ec57ab29c86d632639726631fb2bb178d23e1c91",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/tact/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/tact/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/tact/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "task",
        from: "https://github.com/alexanderbrevig/tree-sitter-task",
        revision: "f2cb435c5dbf3ee19493e224485d977cb2d36d8b",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/task/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/task/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "tcl",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-tcl",
        revision: "56ad1fa6a34ba800e5495d1025a9b0fda338d5b8",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/tcl/highlights.scm"),
        )],
    },
    Catalogued {
        name: "teal",
        from: "https://github.com/euclidianAce/tree-sitter-teal",
        revision: "3db655924b2ff1c54fdf6371b5425ea6b5dccefe",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/teal/highlights.scm"),
        )],
    },
    Catalogued {
        name: "templ",
        from: "https://github.com/vrischmann/tree-sitter-templ",
        revision: "68d6707ed20159ae7525241b8161c126dc1c620c",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/templ/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/templ/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/templ/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "tera",
        from: "https://github.com/uncenter/tree-sitter-tera",
        revision: "3a38c368e806268daac9923a27e72bcafbbc16bb",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/tera/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/tera/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "textproto",
        from: "https://github.com/PorterAtGoogle/tree-sitter-textproto",
        revision: "568471b80fd8793d37ed01865d8c2208a9fefd1b",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/textproto/highlights.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/textproto/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "thrift",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-thrift",
        revision: "68fd0d80943a828d9e6f49c58a74be1e9ca142cf",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/thrift/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/thrift/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "tlaplus",
        from: "https://github.com/tlaplus-community/tree-sitter-tlaplus",
        revision: "add40814fda369f6efd989977b2c498aaddde984",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/tlaplus/highlights.scm"),
        )],
    },
    Catalogued {
        name: "todotxt",
        from: "https://github.com/arnarg/tree-sitter-todotxt",
        revision: "3937c5cd105ec4127448651a21aef45f52d19609",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/todotxt/highlights.scm"),
        )],
    },
    Catalogued {
        name: "tolk",
        from: "https://github.com/ton-blockchain/ton-language-server",
        revision: "e90dbb89f8ec8fbf8a16b61a31d6cc19a840de4f",
        subdirectory: "server/src/languages/tolk/tree-sitter-tolk",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/tolk/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/tolk/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "tql",
        from: "https://github.com/tenzir/tree-sitter-tql",
        revision: "477e8ba230867b9135deb7af88ea96f160900173",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/tql/highlights.scm"),
        )],
    },
    Catalogued {
        name: "twig",
        from: "https://github.com/gbprod/tree-sitter-twig",
        revision: "0afd9a6d808944e65a7be393e31868b85345735f",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/twig/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/twig/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "typespec",
        from: "https://github.com/happenslol/tree-sitter-typespec",
        revision: "0ee05546d73d8eb64635ed8125de6f35c77759fe",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/typespec/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/typespec/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/typespec/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "typst",
        from: "https://github.com/uben0/tree-sitter-typst",
        revision: "13863ddcbaa7b68ee6221cea2e3143415e64aea4",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/typst/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/typst/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/typst/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "ungrammar",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-ungrammar",
        revision: "debd26fed283d80456ebafa33a06957b0c52e451",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/ungrammar/highlights.scm"),
        )],
    },
    Catalogued {
        name: "unison",
        from: "https://github.com/kylegoetz/tree-sitter-unison",
        revision: "3c97db76d3cdbd002dfba493620c2d5df2fd6fa9",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/unison/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/unison/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/unison/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "uxntal",
        from: "https://github.com/Jummit/tree-sitter-uxntal",
        revision: "1a44f8d31053096b79c52f10a39da12479edbf64",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/uxntal/highlights.scm"),
        )],
    },
    Catalogued {
        name: "v",
        from: "https://github.com/vlang/v-analyzer",
        revision: "59a8889d84a293d7c0366d14c8dbb0eec24fe889",
        subdirectory: "tree_sitter_v",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/v/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/v/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/v/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "vala",
        from: "https://github.com/vala-lang/tree-sitter-vala",
        revision: "97e6db3c8c73b15a9541a458d8e797a07f588ef4",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/vala/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/vala/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/vala/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "varlink",
        from: "https://github.com/bachorp/tree-sitter-varlink",
        revision: "a80ecffda60b28612cbda652e38d97c1d8b90568",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/varlink/highlights.scm"),
        )],
    },
    Catalogued {
        name: "vento",
        from: "https://github.com/ventojs/tree-sitter-vento",
        revision: "3b32474bc29584ea214e4e84b47102408263fe0e",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/vento/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/vento/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "verilog",
        from: "https://github.com/tree-sitter/tree-sitter-verilog",
        revision: "4457145e795b363f072463e697dfe2f6973c9a52",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/verilog/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/verilog/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/verilog/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "vhdl",
        from: "https://github.com/jpt13653903/tree-sitter-vhdl",
        revision: "b8e31d110c6b039899d0f307792bdb0ff50ece2c",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/vhdl/highlights.scm"),
        )],
    },
    Catalogued {
        name: "vhs",
        from: "https://github.com/charmbracelet/tree-sitter-vhs",
        revision: "9534865e614c95eb9418e5e73f061c32fa4d9540",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/vhs/highlights.scm"),
        )],
    },
    Catalogued {
        name: "vim",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-vim",
        revision: "f3cd62d8bd043ef20507e84bb6b4b53731ccf3a7",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/vim/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/vim/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "wast",
        from: "https://github.com/wasm-lsp/tree-sitter-wasm",
        revision: "2ca28a9f9d709847bf7a3de0942a84e912f59088",
        subdirectory: "wast",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/wast/highlights.scm"),
        )],
    },
    Catalogued {
        name: "wat",
        from: "https://github.com/wasm-lsp/tree-sitter-wasm",
        revision: "2ca28a9f9d709847bf7a3de0942a84e912f59088",
        subdirectory: "wat",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/wat/highlights.scm"),
        )],
    },
    Catalogued {
        name: "werk",
        from: "https://github.com/little-bonsai/tree-sitter-werk",
        revision: "92b0f7fe98465c4c435794a58e961306193d1c1e",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/werk/highlights.scm"),
        )],
    },
    Catalogued {
        name: "wesl",
        from: "https://github.com/wgsl-tooling-wg/tree-sitter-wesl",
        revision: "94ee6122680ef8ce2173853ca7c99f7aaeeda8ce",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/wesl/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/wesl/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/wesl/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "wgsl",
        from: "https://github.com/szebniok/tree-sitter-wgsl",
        revision: "272e89ef2aeac74178edb9db4a83c1ffef80a463",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/wgsl/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/wgsl/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/wgsl/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "wikitext",
        from: "https://github.com/santhoshtr/tree-sitter-wikitext",
        revision: "444214b31695e9dd4d32fb06247397fb8778a9d2",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/wikitext/highlights.scm"),
        )],
    },
    Catalogued {
        name: "wit",
        from: "https://github.com/hh9527/tree-sitter-wit",
        revision: "c917790ab9aec50c5fd664cbfad8dd45110cfff3",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/wit/highlights.scm"),
        )],
    },
    Catalogued {
        name: "wren",
        from: "https://git.sr.ht/~jummit/tree-sitter-wren",
        revision: "6748694be32f11e7ec6b5faeb1b48ca6156d4e06",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/wren/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/wren/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/wren/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "xit",
        from: "https://github.com/synaptiko/tree-sitter-xit",
        revision: "7d7902456061bc2ad21c64c44054f67b5515734c",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/xit/highlights.scm"),
        )],
    },
    Catalogued {
        name: "xml",
        from: "https://github.com/RenjiSann/tree-sitter-xml",
        revision: "48a7c2b6fb9d515577e115e6788937e837815651",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/xml/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/xml/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/xml/textobjects.scm"),
            ),
        ],
    },
    Catalogued {
        name: "xtc",
        from: "https://github.com/Alexis-Lapierre/tree-sitter-xtc",
        revision: "7bc11b736250c45e25cfb0215db2f8393779957e",
        subdirectory: "",
        queries: &[(
            "highlights.scm",
            include_str!("../../catalogue/xtc/highlights.scm"),
        )],
    },
    Catalogued {
        name: "xwiki",
        from: "https://github.com/battesonb/tree-sitter-xwiki",
        revision: "58010c62c63fabbf5a94762bfa8849d4733d1f6c",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/xwiki/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/xwiki/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "yara",
        from: "https://github.com/egibs/tree-sitter-yara",
        revision: "eb3ede203275c38000177f72ec0f9965312806ef",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/yara/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/yara/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "yuck",
        from: "https://github.com/Philipp-M/tree-sitter-yuck",
        revision: "6c60112b3b3e739fb1ca4a8ea4bea2b6ffe11318",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/yuck/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/yuck/injections.scm"),
            ),
        ],
    },
    Catalogued {
        name: "zig",
        from: "https://github.com/tree-sitter-grammars/tree-sitter-zig",
        revision: "6479aa13f32f701c383083d8b28360ebd682fb7d",
        subdirectory: "",
        queries: &[
            (
                "highlights.scm",
                include_str!("../../catalogue/zig/highlights.scm"),
            ),
            (
                "injections.scm",
                include_str!("../../catalogue/zig/injections.scm"),
            ),
            (
                "textobjects.scm",
                include_str!("../../catalogue/zig/textobjects.scm"),
            ),
        ],
    },
];
