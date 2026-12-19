//! Transient menus, as `menus.scm` gives them.

use crate::common;

use common::*;
use vyne_core::{Answered, Effect, Event, Menu};

fn menu(s: &Server) -> &Menu {
    s.editor.session(A).unwrap().menu().expect("a menu")
}

fn closed(s: &Server) -> bool {
    s.editor.session(A).unwrap().menu().is_none()
}

fn asked(s: &Server) -> &str {
    let prompt = s.editor.session(A).unwrap().prompt();
    prompt.expect("a prompt").label()
}

/// The value shown for an entry, and whether it is set.
fn entry(s: &Server, description: &str) -> (String, bool) {
    let mut entries = menu(s).entries.iter();
    let found = entries.find(|entry| entry.description == description);
    let found = found.expect("an entry of that description");
    (found.value.clone(), found.active)
}

const GREET: &str = "(define-menu \"greet-menu\" \"Greet\" \"Choose a greeting.\"
  (list (list \"How\"
              (menu-switch \"- l\" \"Loudly\" \"loud\")
              (menu-option \"- n\" \"Name\" \"name=\")
              (menu-action \"g\" \"Greet\"
                (lambda (cx arguments)
                  (message! cx (string-join arguments \",\"))))
              (menu-submenu \"m\" \"More\" \"more-menu\"))))
(define-menu \"more-menu\" \"More\" \"More greetings.\"
  (list (list \"Other\"
              (menu-action \"w\" \"Wave\" (lambda (cx arguments) (message! cx \"wave\"))))))
(bind-key \"C-c g\" \"greet-menu\")";

#[test]
fn switches_and_options_are_passed_to_the_action_chosen() {
    let mut s = Server::new();
    s.eval(GREET).unwrap();
    s.run("C-c g");
    assert_eq!(menu(&s).title, "Greet");
    assert_eq!(entry(&s, "Loudly"), ("loud".to_owned(), false));
    // Keys choose from the menu and type nothing.
    s.run("- l");
    assert_eq!(entry(&s, "Loudly"), ("loud".to_owned(), true));
    s.run("- n");
    assert_eq!(asked(&s), "Name: ");
    s.run("A d a RET");
    assert_eq!(entry(&s, "Name"), ("name=Ada".to_owned(), true));
    s.run("g");
    assert!(closed(&s));
    assert_eq!(s.heard().last().unwrap(), "loud,name=Ada");
    assert_eq!(s.text(), "");
    // Another time, nothing is set.
    s.run("C-c g");
    assert!(!entry(&s, "Loudly").1);
    // Choosing a switch or a set option again clears it.
    s.run("- l - l - n B RET - n");
    assert!(!entry(&s, "Loudly").1);
    assert_eq!(entry(&s, "Name"), ("name=".to_owned(), false));
}

#[test]
fn menus_are_nested_explained_and_left() {
    let mut s = Server::new();
    s.eval(GREET).unwrap();
    s.run("C-c g - l m");
    assert_eq!(menu(&s).title, "More");
    s.run("DEL");
    assert_eq!(menu(&s).title, "Greet");
    assert!(entry(&s, "Loudly").1);
    s.heard();
    s.run("? g");
    assert_eq!(s.heard(), ["g: Greet (an action)"]);
    assert!(!closed(&s));
    s.run("? z");
    assert_eq!(s.heard(), ["z is not in this menu"]);
    s.run("C-g");
    assert!(closed(&s));
    s.run("a");
    assert_eq!(s.text(), "a");
}

#[test]
fn menus_are_added_to() {
    let mut s = Server::new();
    s.eval(GREET).unwrap();
    s.eval(
        "(add-menu-entry! \"more-menu\" \"Other\"
           (menu-action \"w\" \"Wave twice\" (lambda (cx a) (message! cx \"wave wave\"))))
         (add-menu-entry! \"more-menu\" \"New\"
           (menu-action \"n\" \"Nod\" (lambda (cx a) (message! cx \"nod\"))))",
    )
    .unwrap();
    s.run("C-c g m");
    let listed: Vec<_> = menu(&s)
        .entries
        .iter()
        .map(|entry| (entry.group.as_str(), entry.description.as_str()))
        .collect();
    assert_eq!(
        listed[..2],
        [("Other", "Wave twice"), ("New", "Nod")],
        "{listed:?}"
    );
    s.run("w");
    assert_eq!(s.heard().last().unwrap(), "wave wave");
    let refused = s.eval("(menu-switch \"- x\" \"  \" \"x\")");
    assert!(refused.unwrap_err().contains("needs a description"));
}

#[test]
fn help_is_chosen_from_a_menu() {
    let mut s = Server::new();
    s.run("C-h C-h");
    assert_eq!(menu(&s).title, "Help");
    s.run("- c a");
    assert_eq!(asked(&s), "Apropos command: ");
    s.run("u n d o RET");
    assert!(s.text().starts_with("Commands whose name"), "{}", s.text());
}

#[test]
fn a_menu_defined_again_is_replaced() {
    let mut s = Server::new();
    s.eval(GREET).unwrap();
    s.eval(&GREET.replace("\"g\" \"Greet\"", "\"G\" \"Greet again\""))
        .unwrap();
    s.run("C-c g");
    assert_eq!(entry(&s, "Greet again").0, "");
    s.heard();
    s.run("g");
    assert_eq!(s.heard(), ["g is not in this menu"]);
    s.run("G");
    assert!(closed(&s));
}

#[test]
fn entries_that_could_not_be_chosen_are_refused() {
    let mut s = Server::new();
    for keys in ["?", "DEL", "? x", "x C-g", "C-x s", "M-p"] {
        let refused = s.eval(&format!("(menu-switch \"{keys}\" \"A switch\" \"a\")"));
        assert!(refused.unwrap_err().contains("for itself"), "{keys}");
    }
    let menu = |first: &str, second: &str| {
        format!(
            "(define-menu \"two-menu\" \"Two\" \"Two switches.\"
               (list (list \"A\" (menu-switch \"{first}\" \"One\" \"1\"))
                     (list \"B\" (menu-switch \"{second}\" \"Two\" \"2\"))))"
        )
    };
    for (first, second) in [("a", "a"), ("-", "- b"), ("- b", "-")] {
        let refused = s.eval(&menu(first, second)).unwrap_err();
        assert!(
            refused.contains("each other"),
            "{first}, {second}: {refused}"
        );
    }
    s.eval(&menu("- a", "- b")).unwrap();
    let refused = s.eval("(add-menu-entry! \"two-menu\" \"A\" (menu-switch \"-\" \"Dash\" \"d\"))");
    assert!(refused.unwrap_err().contains("each other"));
}

#[test]
fn hooks_wait_until_a_menu_is_left() {
    let mut s = Server::new();
    s.eval(GREET).unwrap();
    // A file that no other session shows, which would be free to run the hook.
    s.open(A, "/alone", "");
    s.heard();
    s.run("C-c g -");
    // A hook becomes due for the buffer shown while the menu is half way.
    s.eval(
        "(add-hook! \"text-mode-hook\" \"say\" (lambda (cx) (message! cx \"hooked\")))
         (file-mode! \"alone\" \"text-mode\")",
    )
    .unwrap();
    s.heard();
    s.send(vyne_core::Event::Viewport {
        session: A,
        rows: 20,
    });
    s.settle();
    s.run("l");
    assert!(entry(&s, "Loudly").1);
    assert_eq!(s.heard(), Vec::<String>::new());
    s.run("C-g");
    assert_eq!(s.heard(), ["Quit", "hooked"]);
}

/// The defaults the core was last asked to keep.
fn kept(s: &Server) -> Answered {
    let asked = s.asked.iter().rev();
    let mut kept = asked.filter_map(|effect| match effect {
        Effect::KeepDefaults { defaults, .. } => Some(defaults.clone()),
        _ => None,
    });
    kept.next().expect("defaults to keep")
}

#[test]
fn what_is_set_is_saved_as_the_defaults() {
    let mut s = Server::new();
    s.eval(GREET).unwrap();
    s.run("C-c g - l - n A d a RET C-x s");
    assert_eq!(s.heard().last().unwrap(), "Saved as the defaults of Greet");
    assert_eq!(kept(&s)["greet-menu"], ["- l\ton", "- n\tAda"]);
    // The menu stays, and starts with them next time, changed or not.
    s.run("- l C-g C-c g");
    assert_eq!(entry(&s, "Loudly"), ("loud".to_owned(), true));
    assert_eq!(entry(&s, "Name"), ("name=Ada".to_owned(), true));
    // Saving with nothing set forgets them.
    s.run("- l - n C-x s");
    assert_eq!(s.heard().last().unwrap(), "Greet has no defaults now");
    assert!(kept(&s).is_empty());
    s.run("C-g C-c g");
    assert!(!entry(&s, "Loudly").1);
    // Those an earlier run kept are taken in.
    s.run("C-g");
    let mut earlier = Answered::new();
    earlier.insert("greet-menu".to_owned(), vec!["- n\tBo".to_owned()]);
    s.send(Event::DefaultsLoaded {
        result: Ok(earlier),
    });
    s.run("C-c g");
    assert_eq!(entry(&s, "Name"), ("name=Bo".to_owned(), true));
}

#[test]
fn what_actions_were_given_is_recalled() {
    let mut s = Server::new();
    s.eval(GREET).unwrap();
    s.run("C-c g M-p");
    assert_eq!(s.heard().last().unwrap(), "Nothing used before");
    s.run("- l g");
    s.run("C-c g - n C y RET g");
    // Latest first, and back again to nothing set.
    s.run("C-c g M-p");
    assert_eq!(entry(&s, "Name"), ("name=Cy".to_owned(), true));
    assert!(!entry(&s, "Loudly").1);
    s.run("M-p");
    assert!(entry(&s, "Loudly").1);
    assert!(!entry(&s, "Name").1);
    s.run("M-p");
    assert_eq!(s.heard().last().unwrap(), "Nothing used before");
    assert!(entry(&s, "Loudly").1);
    s.run("M-n");
    assert_eq!(entry(&s, "Name"), ("name=Cy".to_owned(), true));
    s.run("M-n");
    assert!(!entry(&s, "Loudly").1 && !entry(&s, "Name").1);
    s.run("M-n");
    assert_eq!(s.heard().last().unwrap(), "Nothing used after");
    // ? says what these keys do, without doing it.
    s.run("? M-p");
    assert_eq!(s.heard().last().unwrap(), "M-p: used before");
    assert!(!entry(&s, "Name").1);
}

#[test]
fn a_menu_has_a_chosen_row_that_the_arrows_move_and_ret_runs() {
    let mut s = Server::new();
    s.eval(
        "(define-menu \"pick-menu\" \"Pick\" \"Choose.\"
  (list (list \"Do\"
              (menu-action \"a\" \"First\" (lambda (cx arguments) (message! cx \"first\")))
              (menu-destructive (menu-action \"b\" \"Second\" (lambda (cx arguments) (message! cx \"second\"))))
              (menu-destructive (menu-action \"c\" \"Third\" (lambda (cx arguments) (message! cx \"third\")) ) \"cannot be undone\"))))
(bind-key \"C-c p\" \"pick-menu\")",
    )
    .unwrap();
    s.run("C-c p");
    let danger = |s: &Server| -> Vec<String> {
        menu(s)
            .entries
            .iter()
            .map(|entry| entry.danger.clone())
            .collect()
    };
    // The first action is chosen, as the arguments and the menu's own keys are not actions.
    assert_eq!(menu(&s).entries[menu(&s).selected].description, "First");
    assert_eq!(&danger(&s)[..3], ["", "asks first", "cannot be undone"]);
    s.run("C-n");
    assert_eq!(menu(&s).entries[menu(&s).selected].description, "Second");
    s.run("<down> C-p");
    assert_eq!(menu(&s).entries[menu(&s).selected].description, "Second");
    s.heard();
    s.run("RET");
    assert!(closed(&s));
    assert_eq!(s.heard().last().unwrap(), "second");
    // An entry keyed by RET itself keeps the key.
    s.eval(
        "(define-menu \"ret-menu\" \"Ret\" \"Choose.\"
  (list (list \"Do\" (menu-action \"RET\" \"Go\" (lambda (cx arguments) (message! cx \"gone\"))))))
(bind-key \"C-c r\" \"ret-menu\")",
    )
    .unwrap();
    s.run("C-c r RET");
    assert_eq!(s.heard().last().unwrap(), "gone");
}

#[test]
fn an_entry_that_cannot_act_says_why_and_ret_runs_the_chosen_row() {
    let mut s = Server::new();
    s.eval(
        "(define-menu \"off-menu\" \"Off\" \"Choose.\"
  (list (list \"Do\"
              (menu-action \"a\" \"First\" (lambda (cx arguments) (message! cx \"first\")))
              (menu-action \"RET\" \"Go\" (lambda (cx arguments) (message! cx \"gone\")))
              (menu-unavailable
                (menu-action \"p\" \"Pause\" (lambda (cx arguments) (message! cx \"paused\")))
                \"nothing runs\"))))
(bind-key \"C-c o\" \"off-menu\")",
    )
    .unwrap();
    s.run("C-c o");
    let pause = menu(&s).entries[2].clone();
    assert_eq!((pause.off, pause.active), (true, false));
    assert_eq!(pause.value, "nothing runs");
    s.heard();
    s.run("p");
    assert_eq!(s.heard(), ["Pause: nothing runs"]);
    assert!(!closed(&s));
    s.run("C-g C-c o");
    // RET is the key of an entry, which the menu begins on: another row chosen, RET runs it.
    assert_eq!(menu(&s).entries[menu(&s).selected].description, "Go");
    s.run("C-p RET");
    assert!(closed(&s));
    assert_eq!(s.heard().last().unwrap(), "first");
}
