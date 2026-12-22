use music_audio::Output;
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};

// A route change or media-services reset can replace the audio graph.
// Never allow overlapping render blocks to alias the unique ring reader.
// Allocate both objects once when the host takes the output.
pub(super) fn into_handle(output: Output) -> u64 {
    let output = Box::into_raw(Box::new(output));
    Box::into_raw(Box::new(AtomicPtr::new(output))) as u64
}

/// Render planar stereo PCM. No allocation, waiting or UniFFI lifting.
///
/// # Safety
/// The handle must be live and obtained from MusicSession::take_output.
/// Both destinations must be aligned, writable buffers of at least `frames`
/// floats, exclusive to this call and disjoint from each other and the handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn music_audio_render(
    handle: u64,
    left: *mut f32,
    right: *mut f32,
    frames: u32,
) -> u32 {
    if handle == 0 || left.is_null() || right.is_null() || frames == 0 {
        return 0;
    }
    let count = frames as usize;
    // SAFETY: The native output owner upholds this function's contract.
    let (slot, left, right) = unsafe {
        (
            &*(handle as *const AtomicPtr<Output>),
            std::slice::from_raw_parts_mut(left, count),
            std::slice::from_raw_parts_mut(right, count),
        )
    };
    // One exchange claims the consumer until the matching release store.
    // A late callback gets silence immediately, without consuming audio.
    let output = slot.swap(ptr::null_mut(), Ordering::Acquire);
    if output.is_null() {
        left.fill(0.);
        right.fill(0.);
        return 0;
    }
    // SAFETY: Only this callback owns the non-null pointer.
    let played = unsafe { &mut *output }.render(count, |i, l, r| {
        left[i] = l;
        right[i] = r;
    });
    slot.store(output, Ordering::Release);
    played as u32
}

/// # Safety
/// Release exactly once after the last callback on the handle has returned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn music_audio_release(handle: u64) {
    if handle != 0 {
        // SAFETY: The host retains the slot until the last callback has
        // returned the original output pointer. Both were boxed above.
        let slot = unsafe { Box::from_raw(handle as *mut AtomicPtr<Output>) };
        let output = slot.load(Ordering::Acquire);
        if !output.is_null() {
            drop(unsafe { Box::from_raw(output) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn render_silence_and_release() {
        let (_engine, output) = music_audio::Engine::new(48000);
        let handle = into_handle(output);
        let mut left = [1.; 512];
        let mut right = [1.; 512];
        // SAFETY: Both buffers are live, unique and 512 samples long.
        unsafe {
            assert_eq!(
                music_audio_render(handle, left.as_mut_ptr(), right.as_mut_ptr(), 512),
                0
            );
            music_audio_release(handle);
        }
        assert_eq!(left, [0.; 512]);
        assert_eq!(right, [0.; 512]);
    }

    #[test]
    fn overlapping_callbacks_get_silence_without_taking_the_consumer() {
        let (_engine, output) = music_audio::Engine::new(48_000);
        let handle = into_handle(output);
        let mut left = [1.; 129];
        let mut right = [1.; 129];
        // SAFETY: Hold the same claim as a live first callback. Both
        // destination buffers belong exclusively to the second call.
        unsafe {
            let slot = &*(handle as *const AtomicPtr<Output>);
            let first = slot.swap(ptr::null_mut(), Ordering::Acquire);
            assert!(!first.is_null());
            assert_eq!(
                music_audio_render(handle, left.as_mut_ptr(), right.as_mut_ptr(), 128),
                0
            );
            assert!(slot.load(Ordering::Relaxed).is_null());
            slot.store(first, Ordering::Release);
            assert_eq!(&left[..128], &[0.; 128]);
            assert_eq!(&right[..128], &[0.; 128]);
            assert_eq!([left[128], right[128]], [1.; 2]);
            music_audio_release(handle);
        }
    }
}
