use super::*;

#[test]
fn arbitrary_decoder_packet_boundaries_produce_identical_audio() {
    fn render(rate: u32, speed: u16, frames_per_packet: usize) -> Vec<[f32; 2]> {
        let (engine, mut output) = crate::Engine::new(48_000);
        engine.set_speed(speed);
        let voice = engine.begin(0, true);
        let mut converter = Converter::new(&voice, rate).unwrap();
        let input: Vec<_> = (0..1_937)
            .flat_map(|i| {
                let v = (i % 19) as f32 / 22.;
                [v, -v]
            })
            .collect();
        for packet in input.chunks(frames_per_packet * 2) {
            converter.push(packet).unwrap();
        }
        converter.finish().unwrap();
        let mut rendered = Vec::new();
        let n = output.render(4_608, |_, l, r| rendered.push([l, r]));
        rendered.truncate(n);
        assert!(engine.finished());
        assert_eq!(engine.underruns(), 0);
        let expected = (1_937. * 48_000. * 100. / f64::from(rate) / f64::from(speed)).round();
        assert!(n.abs_diff(expected as usize) <= 1);
        rendered
    }
    for (rate, speed) in [(48_000, 100), (44_100, 50), (48_000, 150), (96_000, 200)] {
        let whole = render(rate, speed, 1_937);
        for packet in [1, 229, 512, 576, 1_024] {
            assert_eq!(render(rate, speed, packet), whole);
        }
    }
}

#[test]
fn volume_ramps_both_channels_on_the_decoder_before_output() {
    let (engine, mut output) = crate::Engine::new(48_000);
    let voice = engine.begin(0, true);
    let mut converter = Converter::new(&voice, 48_000).unwrap();
    let block: Vec<_> = (0..BLOCK).flat_map(|_| [0.8, -0.4]).collect();
    converter.push(&block).unwrap();
    engine.set_volume(50);
    converter.push(&block).unwrap();
    converter.finish().unwrap();
    let mut previous = 0.8;
    assert_eq!(
        output.render(BLOCK * 2, |i, l, r| {
            if i >= BLOCK {
                assert!(l <= previous && previous - l < 0.003);
                assert_eq!(l, -2. * r);
                previous = l;
            }
        }),
        BLOCK * 2
    );
    assert!((previous - 0.2).abs() < 0.0001);
}

fn tone(speed: u16, hz: f32, input_rate: u32, output_rate: u32) -> Vec<f32> {
    let mut sampler = Sampler::new(input_rate, output_rate).unwrap();
    let mut scratch = Vec::new();
    let mut samples = Vec::new();
    let source: Vec<_> = (0..input_rate)
        .flat_map(|i| {
            let s = (i as f32 * std::f32::consts::TAU * hz / input_rate as f32).sin();
            [s, s]
        })
        .collect();
    let (chunks, tail) = source.as_chunks::<{ BLOCK * 2 }>();
    for chunk in chunks {
        samples.extend_from_slice(
            sampler
                .process(chunk, speed, false, &mut scratch)
                .unwrap_or(&scratch),
        );
    }
    samples.extend_from_slice(
        sampler
            .process(tail, speed, true, &mut scratch)
            .unwrap_or(&scratch),
    );
    samples.into_iter().step_by(2).collect()
}

#[test]
fn pitch_and_duration_follow_speed_at_all_presets_and_between() {
    for speed in [50, 75, 99, 100, 101, 137, 150, 200] {
        for input in [44_100, 48_000] {
            let samples = tone(speed, 440., input, 48_000);
            let expected = (4_800_000.0 / f64::from(speed)).round() as usize;
            assert!(
                expected.abs_diff(samples.len()) <= 1,
                "{input} Hz speed={speed} expected {expected}, got {}",
                samples.len()
            );
            let crossings = samples
                .windows(2)
                .filter(|w| w[0] <= 0. && w[1] > 0.)
                .count();
            let hz = crossings as f32 * 48000.0 / samples.len() as f32;
            assert!(
                (hz - 4.4 * speed as f32).abs() < 2.1,
                "speed={speed} measured {hz}"
            );
        }
    }
}

#[test]
fn double_speed_rejects_out_of_band_energy() {
    let out = tone(200, 16000., 48000, 48000);
    let peak = out[100..out.len() - 100]
        .iter()
        .map(|x| x.abs())
        .fold(0.0, f32::max);
    assert!(peak < 0.02, "aliased peak {peak}");
}

#[test]
fn returning_from_double_speed_releases_lookahead_and_restores_exact_pass_through() {
    let mut sampler = Sampler::new(48_000, 48_000).unwrap();
    let mut scratch = Vec::new();
    let first: Vec<_> = (0..BLOCK)
        .flat_map(|i| [i as f32 / BLOCK as f32, -(i as f32) / BLOCK as f32])
        .collect();
    let next = vec![0.625; 2 * BLOCK];
    assert!(sampler.process(&first, 200, false, &mut scratch).is_none());
    let consumed = scratch.len() * 2;
    assert!(consumed < first.len());
    assert!(sampler.process(&next, 100, false, &mut scratch).is_none());
    assert_eq!(scratch, [&first[consumed..], &next].concat());
    // Subsequent blocks borrow the PCM directly, including a partial tail.
    assert!(std::ptr::eq(
        sampler.process(&first, 100, false, &mut scratch).unwrap(),
        first.as_slice()
    ));
    assert_eq!(
        sampler.process(&next[..46], 100, true, &mut scratch),
        Some(&next[..46])
    );
}

#[test]
fn changing_speed_preserves_both_channels_and_the_exact_source_phase() {
    for (source, sink) in [(48_000, 48_000), (44_100, 48_000), (96_000, 44_100)] {
        let (engine, mut output) = crate::Engine::new(sink);
        let voice = engine.begin(0, true);
        let mut converter = Converter::new(&voice, source).unwrap();
        let mut source_ticks = 0_u64;
        let mut fed = 0_u64;
        let mut input = [0.; BLOCK * 2];
        let sine = |seconds: f64| (440. * std::f64::consts::TAU * seconds).sin() as f32;
        for speed in std::iter::repeat_n(100, 10).chain([
            150, 75, 200, 50, 100, 101, 99, 117, 163, 135, 100, 50, 200, 100,
        ]) {
            engine.set_speed(speed);
            for frame in input.as_chunks_mut::<2>().0 {
                frame[0] = 0.6;
                frame[1] = 0.6 * sine(fed as f64 / f64::from(source));
                fed += 1;
            }
            converter.push(&input).unwrap();
            let available = output.consumer.slots();
            if source_ticks == 0 && available < output.preroll {
                continue;
            }
            let heard = output.render(available, |_, l, r| {
                let time = source_ticks as f64 / (f64::from(sink) * 100.);
                if time > 0.005 {
                    // No fades, clicks, duplicated or missing source frames.
                    assert!((l - 0.6).abs() < 0.0001, "{source} {speed} at {time}: {l}");
                    assert!(
                        (r - 0.6 * sine(time)).abs() < 0.0001,
                        "{source} {speed} at {time}: {r}"
                    );
                }
                source_ticks += u64::from(speed);
            });
            assert_eq!(available, heard);
            assert_eq!(
                u64::from(engine.position_ms()),
                source_ticks * 10 / u64::from(sink)
            );
        }
        converter.finish().unwrap();
        output.render(output.consumer.slots(), |_, _, _| {});
        assert!(engine.finished());
        assert_eq!(engine.underruns(), 0);
        assert!(u64::from(engine.position_ms()).abs_diff(fed * 1_000 / u64::from(source)) <= 1);
    }
}

#[test]
fn the_passband_survives_while_frequencies_above_output_nyquist_are_rejected() {
    for (source, sink, speed) in [
        (44_100, 48_000, 174),
        (96_000, 48_000, 200),
        (192_000, 44_100, 150),
        (48_000, 16_000, 200),
        (384_000, 8_000, 200),
    ] {
        let mut sampler = Sampler::new(source, sink).unwrap();
        let mut scratch = Vec::new();
        let mut block = [0.; BLOCK * 2];
        let mut peak = 0_f32;
        let mut alias = 0_f32;
        let warmup = sampler.span.div_ceil(BLOCK) + 1;
        for n in 0..warmup + 12 {
            for (i, frame) in block.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let nyquist = f64::from(sink) * 50. / f64::from(speed);
                let phase =
                    std::f64::consts::TAU * (n * BLOCK + i) as f64 * nyquist / f64::from(source);
                frame[0] = (phase * 0.8).sin() as f32;
                frame[1] = (phase * 1.005).sin() as f32;
            }
            let samples = sampler
                .process(&block, speed, false, &mut scratch)
                .unwrap_or(&scratch);
            if n >= warmup {
                for f in samples.as_chunks::<2>().0 {
                    peak = peak.max(f[0].abs());
                    alias = alias.max(f[1].abs());
                }
            }
        }
        assert!(
            peak > 0.93 && peak < 1.001,
            "{source} -> {sink}, passband {peak}"
        );
        assert!(alias < 0.0001, "{source} -> {sink}, aliased peak {alias}");
    }
}

#[test]
fn first_and_last_frames_survive_short_blocks_and_extreme_conversion_ratios() {
    for (source, sink, speed) in [
        (8_000, 384_000, 50),
        (384_000, 8_000, 200),
        (48_000, 48_000, 100),
    ] {
        for n in [1, 11, 311, 511, 512, 617] {
            let mut sampler = Sampler::new(source, sink).unwrap();
            let mut scratch = Vec::new();
            let data = vec![0.45; n * 2];
            let (chunks, tail) = data.as_chunks::<{ BLOCK * 2 }>();
            let mut frames = 0;
            for chunk in chunks {
                let samples = sampler
                    .process(chunk, speed, false, &mut scratch)
                    .unwrap_or(&scratch);
                frames += samples.len() / 2;
            }
            let samples = sampler
                .process(tail, speed, true, &mut scratch)
                .unwrap_or(&scratch);
            frames += samples.len() / 2;
            let expected =
                (n as u64 * u64::from(sink) * 100).div_ceil(u64::from(source) * u64::from(speed));
            assert_eq!(frames as u64, expected, "{source} {sink}, {n} frames");
        }
    }
}
