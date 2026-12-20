//! `desktop/background` behind a minimal C ABI for wasm32-unknown-unknown:
//! what `web/src/voice/backgroundWorker.ts` calls. The module imports
//! nothing.

use gelabber_background::{SIDE, Segmenter, backdrop::Backdrop};

pub struct State {
    segmenter: Segmenter,
    /// Red, green, blue and alpha, as WebGL reads pixels back.
    pixels: Vec<u8>,
    backdrop: Vec<u8>,
}

/// Builds the model; null on failure.
#[unsafe(no_mangle)]
pub extern "C" fn create() -> *mut State {
    match Segmenter::new() {
        Ok(segmenter) => Box::into_raw(Box::new(State {
            segmenter,
            pixels: vec![0; SIDE * SIDE * 4],
            backdrop: Vec::new(),
        })),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Rows and columns of the picture and of the mask.
#[unsafe(no_mangle)]
pub extern "C" fn side() -> usize {
    SIDE
}

/// Where the caller puts the picture, four bytes a pixel.
///
/// # Safety
/// `state` must come from [`create`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pixels(state: *mut State) -> *mut u8 {
    unsafe { (*state).pixels.as_mut_ptr() }
}

/// Finds the person in the picture: the mask, one byte a pixel.
///
/// # Safety
/// `state` must come from [`create`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn run(state: *mut State) -> *const u8 {
    let state = unsafe { &mut *state };
    let input = state.segmenter.input().as_chunks_mut::<3>().0;
    for (to, [red, green, blue, _]) in input.iter_mut().zip(state.pixels.as_chunks::<4>().0) {
        *to = [*red, *green, *blue].map(|value| f32::from(value) / 255.0);
    }
    state.segmenter.run().as_ptr()
}

/// Draws the built-in background number `index` (the order of
/// `Backdrop::ALL`), four bytes a pixel; null for an unknown number. The
/// next call replaces it.
///
/// # Safety
/// `state` must come from [`create`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn backdrop(
    state: *mut State,
    index: usize,
    width: usize,
    height: usize,
) -> *const u8 {
    let state = unsafe { &mut *state };
    let Some(backdrop) = Backdrop::ALL.get(index) else {
        return std::ptr::null();
    };
    state.backdrop = backdrop
        .draw(width, height)
        .flat_map(|[red, green, blue]| [red, green, blue, 255.0].map(|value| (value + 0.5) as u8))
        .collect();
    state.backdrop.as_ptr()
}
