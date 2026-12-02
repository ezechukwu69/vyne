// TODO(sam): Support remote workspaces over SSH
pub fn a() {}

// FIXME: this leaks a handle
pub fn b() {
    todo!("write b")
}

pub fn c() {
    unimplemented!()
}

pub fn d() -> &'static str {
    "TODO in a string is not a marker"
}

/* HACK: works around the old parser */
pub fn e() {}
