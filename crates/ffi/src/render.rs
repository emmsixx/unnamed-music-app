use music_audio::Output;

/// Render planar stereo PCM. No allocation, synchronization or UniFFI lifting.
///
/// # Safety
/// The handle must point to a live Output from MusicSession::take_output,
/// exclusive to this callback. Both destinations must be distinct, aligned,
/// writable buffers of at least `frames` floats and must not alias the handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn music_audio_render(
    handle: u64,
    left: *mut f32,
    right: *mut f32,
    frames: u32,
) -> u32 {
    if handle == 0 || left.is_null() || right.is_null() {
        return 0;
    }
    let count = frames as usize;
    // SAFETY: The native output owner upholds this function's contract.
    let (output, left, right) = unsafe {
        (
            &mut *(handle as *mut Output),
            std::slice::from_raw_parts_mut(left, count),
            std::slice::from_raw_parts_mut(right, count),
        )
    };
    output.render(count, |i, l, r| {
        left[i] = l;
        right[i] = r;
    }) as u32
}

/// # Safety
/// Release exactly once after the last callback on the handle has returned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn music_audio_release(handle: u64) {
    if handle != 0 {
        // SAFETY: The host has stopped rendering and is returning the sole box.
        drop(unsafe { Box::from_raw(handle as *mut Output) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn render_silence_and_release() {
        let (_engine, output) = music_audio::Engine::new(48000);
        let handle = Box::into_raw(Box::new(output)) as u64;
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
}
