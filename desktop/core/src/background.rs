//! The camera's background effects (GEL-184): `gelabber-background` handed to
//! the native core as the functions of `gm_background_filter`. The core holds
//! the effect (desktop/native/src/background_filter.h): it runs it on a
//! thread of its own and sends nothing but finished pictures.

use std::{
    ffi::{CStr, c_char, c_int, c_void},
    panic::{AssertUnwindSafe, catch_unwind},
    slice,
    sync::Once,
};

use gelabber_background::picture::{Compositor, Effect, Frame, Plane, PlaneMut};

use crate::{ffi, strong_filter::write_error};

/// Hands the functions to the core once; cameras opened afterwards offer
/// effects.
pub(crate) fn register() {
    static REGISTERED: Once = Once::new();
    REGISTERED.call_once(|| {
        static FILTER: ffi::gm_background_filter = ffi::gm_background_filter {
            create: Some(create),
            process: Some(process),
            destroy: Some(destroy),
        };
        // SAFETY: the core copies the functions, which live as long as the
        // program and do not unwind.
        unsafe { ffi::gm_set_background_filter(&FILTER) }
    });
}

unsafe extern "C" fn create(effect: *const c_char, error: *mut c_char, size: usize) -> *mut c_void {
    // SAFETY: the core passes a NUL-terminated name that lives for the call.
    let effect = unsafe { CStr::from_ptr(effect) }.to_string_lossy();
    let built = catch_unwind(|| {
        Compositor::new(Effect::from_id(&effect).ok_or(format!("no background {effect}"))?)
    })
    .unwrap_or_else(|_| Err("building the background effect panicked".to_owned()));
    match built {
        Ok(compositor) => Box::into_raw(Box::new(compositor)).cast(),
        Err(message) => {
            write_error(&message, error, size);
            std::ptr::null_mut()
        }
    }
}

unsafe extern "C" fn process(
    filter: *mut c_void,
    width: c_int,
    height: c_int,
    input: *const *const u8,
    input_stride: *const c_int,
    output: *const *mut u8,
    output_stride: *const c_int,
) -> c_int {
    let (Ok(width), Ok(height)) = (usize::try_from(width), usize::try_from(height)) else {
        return -1;
    };
    let rows = [height, height.div_ceil(2), height.div_ceil(2)];
    let length = |stride: c_int, plane: usize| usize::try_from(stride).unwrap_or(0) * rows[plane];
    // SAFETY: the core passes three planes each, of `stride` bytes for every
    // row, which do not overlap and live for the call, and a filter from
    // `create` that one thread uses at a time.
    let (compositor, planes, output) = unsafe {
        let stride = |of: *const c_int, plane: usize| *of.add(plane);
        (
            &mut *filter.cast::<Compositor>(),
            [0, 1, 2].map(|plane| Plane {
                bytes: slice::from_raw_parts(
                    *input.add(plane),
                    length(stride(input_stride, plane), plane),
                ),
                stride: stride(input_stride, plane) as usize,
            }),
            [0, 1, 2].map(|plane| PlaneMut {
                bytes: slice::from_raw_parts_mut(
                    *output.add(plane),
                    length(stride(output_stride, plane), plane),
                ),
                stride: stride(output_stride, plane) as usize,
            }),
        )
    };
    let frame = Frame {
        width,
        height,
        planes,
    };
    match catch_unwind(AssertUnwindSafe(|| compositor.process(&frame, output))) {
        Ok(Ok(())) => 0,
        _ => -1,
    }
}

unsafe extern "C" fn destroy(filter: *mut c_void) {
    // SAFETY: a filter from `create`, given back once.
    let compositor = unsafe { Box::from_raw(filter.cast::<Compositor>()) };
    let _ = catch_unwind(AssertUnwindSafe(move || drop(compositor)));
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = 64;
    const HEIGHT: usize = 48;

    /// An empty room through the C functions, as the core calls them.
    #[test]
    fn the_c_functions_replace_a_room_nobody_is_in() {
        let room = [
            vec![200u8; WIDTH * HEIGHT],
            vec![128; WIDTH * HEIGHT / 4],
            vec![128; WIDTH * HEIGHT / 4],
        ];
        let mut finished = room.clone();
        let strides = [WIDTH, WIDTH / 2, WIDTH / 2].map(|stride| stride as c_int);
        let mut error = [0 as c_char; 64];
        // SAFETY: whole planes and a 64-byte buffer; the effect is used and
        // freed once.
        let result = unsafe {
            let made = create(c"dusk".as_ptr(), error.as_mut_ptr(), error.len());
            assert!(!made.is_null());
            let result = process(
                made,
                WIDTH as c_int,
                HEIGHT as c_int,
                room.each_ref().map(|plane| plane.as_ptr()).as_ptr(),
                strides.as_ptr(),
                finished.each_mut().map(|plane| plane.as_mut_ptr()).as_ptr(),
                strides.as_ptr(),
            );
            destroy(made);
            result
        };
        assert_eq!(result, 0);
        let kept = finished[0].iter().filter(|&&luma| luma == 200).count();
        assert!(kept < WIDTH * HEIGHT / 20, "{kept} pixels of the room");
    }

    #[test]
    fn an_unknown_effect_is_refused_with_its_name() {
        let mut error = [0 as c_char; 64];
        // SAFETY: a 64-byte buffer that ends in a NUL afterwards.
        let message = unsafe {
            assert!(create(c"beach".as_ptr(), error.as_mut_ptr(), error.len()).is_null());
            CStr::from_ptr(error.as_ptr())
        };
        assert_eq!(message, c"no background beach");
    }
}
