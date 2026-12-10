//! Native binary entrypoint. The app itself lives in the library root
//! (src/lib.rs) so the wasm build can export the same start function
//! through wasm_bindgen(start); this stub only forwards main to it.

fn main() {
    kumo_rune::start();
}
