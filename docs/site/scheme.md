# Scheme

**Vyne cannot be used yet, and nothing can be scripted yet.**

Vyne is to be written largely in Scheme: commands, modes, key bindings and the layout of
the interface, on a core written in Rust. You will be able to read and replace them. The
core handles text, drawing and the work Scheme asks it to do.

Pressing keys is kept fast on a best-effort basis: common editing keys can run directly
in the core. A key that runs Scheme may now and then be delayed while Scheme frees
memory.

The runtime that will run this code exists. No Scheme functions are provided to it yet,
so there is no function reference.
