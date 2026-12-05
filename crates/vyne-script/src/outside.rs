//! Granting programs outside the editor access to its API, for `outside.scm`.

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::outside::{grant, grants, revoke};

pub(crate) fn register(engine: &mut Engine) {
    // "token" then the token, or "error" then why not.
    engine.register_fn(
        "%outside-grant",
        |name: String, allowed: String| match grant(&name, &allowed) {
            Ok(token) => vec!["token".to_owned(), token],
            Err(why) => vec!["error".to_owned(), why],
        },
    );
    engine.register_fn("%outside-revoke", |name: String| match revoke(&name) {
        Ok(true) => format!("Revoked the access of {name}"),
        Ok(false) => format!("{name} had no access"),
        Err(why) => why,
    });
    engine.register_fn("%outside-grants", || {
        let all = grants().into_iter().map(|grant| {
            let allowed: Vec<&str> = grant.scopes.iter().map(|scope| scope.name()).collect();
            vec![grant.name, allowed.join(" ")]
        });
        all.collect::<Vec<_>>()
    });
}
