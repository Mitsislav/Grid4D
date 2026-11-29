//! Any text as a formula (step 18.2, D48): it must compile or give an error
//! whose column lies within the text (or just past its end), and a compiled
//! one must run on any values without panicking, giving a finite number.
//!
//! cargo +nightly fuzz run formula fuzz/corpus/formula

#![no_main]

use grid4d_geom::{field::FORMULA_VARIABLES, formula::Program};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    match Program::compile(text, &FORMULA_VARIABLES) {
        Ok(program) => {
            let mut stack = Vec::new();
            for values in [[0.0f32; 11], [1e30; 11], [-7.5; 11], [f32::NAN; 11]] {
                assert!(program.run(&values, &mut stack).is_finite(), "a finite result");
            }
        }
        Err(error) => {
            let length = text.chars().count();
            assert!(error.column >= 1, "columns start at 1");
            assert!(error.column <= length.max(grid4d_geom::formula::MAX_LENGTH) + 1, "{error}");
        }
    }
});
