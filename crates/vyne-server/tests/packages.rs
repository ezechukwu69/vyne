//! Scheme files that the init file loads.

mod common;

use std::fs;

use common::*;
use vyne_server::*;

#[test]
fn a_path_an_init_file_requires_is_looked_for_beside_it() {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("packages")).unwrap();
    // A package that requires a file of its own, and one of Steel's.
    directory.file(
        "packages/words.scm",
        "(define (word) \"beside\") (provide word)",
    );
    directory.file(
        "packages/say.scm",
        "(require \"words.scm\")
         (require \"steel/result\")
         (define-command 'say 'user \"Say a word.\" \"(say cx)\"
           (lambda (cx) (message! cx (word))))
         (bind-key \"C-c s\" 'say)",
    );
    directory.file(
        "packages/other.scm",
        "(define (other) \"dotted\") (provide other)",
    );
    let init = directory.file(
        "init.scm",
        "(require \"packages/say.scm\")
         (require \"./packages/other.scm\")
         (define-command 'tell 'user \"Say another.\" \"(tell cx)\"
           (lambda (cx) (message! cx (other))))
         (bind-key \"C-c t\" 'tell)",
    );
    let options = Options {
        init: Some(init.into()),
        ..Options::default()
    };
    let server = Server::start(options).unwrap();
    let mut a = TestClient::new(&server);
    a.run("C-c s");
    a.hear("beside");
    a.run("C-c t");
    a.hear("dotted");
}
