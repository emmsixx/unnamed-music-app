//! Optional OpenSubsonic tags. Keep exact equality for queue comparisons,
//! and use the server's units again when writing a saved queue.
use serde::{Deserialize, Deserializer, Serialize, de::IgnoredAny};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(into = "Tags")]
pub struct ReplayGain {
    /// Hundredths of a decibel.
    pub track_gain: Option<i16>,
    pub album_gain: Option<i16>,
    /// Millionths of full scale. Peaks above full scale are possible.
    pub track_peak: Option<u32>,
    pub album_peak: Option<u32>,
}

impl ReplayGain {
    pub const FULL_SCALE: u32 = 1_000_000;
}

#[derive(Deserialize, Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
enum Tags {
    Values {
        #[serde(skip_serializing_if = "Option::is_none")]
        track_gain: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        album_gain: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        track_peak: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        album_peak: Option<f64>,
    },
    #[serde(skip_serializing)]
    Invalid(IgnoredAny),
}

pub(super) fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Option<ReplayGain>, D::Error> {
    // A malformed optional tag must not make a whole playlist unreadable.
    let Tags::Values {
        track_gain,
        album_gain,
        track_peak,
        album_peak,
    } = Tags::deserialize(d)?
    else {
        return Ok(None);
    };
    let gain = |db: f64| {
        let units = (db * 100.).round();
        (f64::from(i16::MIN)..=f64::from(i16::MAX))
            .contains(&units)
            .then_some(units as i16)
    };
    let peak = |value: f64| {
        let units = (value * f64::from(ReplayGain::FULL_SCALE)).round();
        (1.0..=f64::from(u32::MAX))
            .contains(&units)
            .then_some(units as u32)
    };
    let track_gain = track_gain.and_then(gain);
    let album_gain = album_gain.and_then(gain);
    Ok(
        (track_gain.is_some() || album_gain.is_some()).then(|| ReplayGain {
            track_gain,
            album_gain,
            track_peak: track_peak.and_then(peak),
            album_peak: album_peak.and_then(peak),
        }),
    )
}

impl From<ReplayGain> for Tags {
    fn from(tags: ReplayGain) -> Self {
        let gain = |db| f64::from(db) / 100.;
        let peak = |value| f64::from(value) / f64::from(ReplayGain::FULL_SCALE);
        Self::Values {
            track_gain: tags.track_gain.map(gain),
            album_gain: tags.album_gain.map(gain),
            track_peak: tags.track_peak.map(peak),
            album_peak: tags.album_peak.map(peak),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::TrackInfo;
    use serde_json::json;

    #[test]
    fn replay_gain_is_optional_and_round_trips_without_changing_a_queue() {
        for value in [
            json!(null),
            json!({}),
            json!([6, 3, 0.5, 1]),
            json!({"trackGain":"loud"}),
            json!({"albumGain":1e30}),
        ] {
            let track: TrackInfo =
                serde_json::from_value(json!({"id":"1","replayGain":value})).unwrap();
            assert_eq!(track.replay_gain, None);
            assert!(
                serde_json::to_value(track)
                    .unwrap()
                    .get("replayGain")
                    .is_none()
            );
        }
        for peak in [0.0001, 0.41237, 0.9876543, 1.03] {
            let track: TrackInfo = serde_json::from_value(json!({"replayGain":{
                "trackGain":-7.58,"albumGain":0,"trackPeak":peak,"albumPeak":1.07
            }}))
            .unwrap();
            assert_eq!(track.replay_gain.unwrap().track_gain, Some(-758));
            let saved = serde_json::to_vec(&track).unwrap();
            assert_eq!(serde_json::from_slice::<TrackInfo>(&saved).unwrap(), track);
        }
    }
}
