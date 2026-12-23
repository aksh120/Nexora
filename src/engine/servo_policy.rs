//! Release qualification for the in-process Servo candidate.
//! Child-process runs and installed SDKs cannot qualify a native renderer.
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize)]
pub enum Verdict {
    Passed,
    Failed,
    Unverified,
}

#[derive(Clone, Copy, Debug, Serialize, serde::Deserialize)]
pub struct NativeReview {
    pub compatibility: Verdict,
    pub isolation: Verdict,
    pub performance: Verdict,
    pub playback: Verdict,
}

// Release-owned evidence. This is deliberately not a user preference or a
// file loaded from the browser profile. The five-view probe has no private
// contexts or media backend, and cannot qualify these areas.
pub const REVIEW: NativeReview = NativeReview {
    compatibility: Verdict::Unverified,
    isolation: Verdict::Failed,
    performance: Verdict::Unverified,
    playback: Verdict::Failed,
};

impl NativeReview {
    fn checks(self) -> [(&'static str, Verdict); 4] {
        [
            ("Compatibility", self.compatibility),
            ("Isolation", self.isolation),
            ("Performance", self.performance),
            ("Playback", self.playback),
        ]
    }

    pub fn qualifies(self) -> bool {
        self.checks().iter().all(|(_, v)| *v == Verdict::Passed)
    }

    pub fn summary(self) -> String {
        self.checks()
            .into_iter()
            .map(|(name, v)| {
                let state = match v {
                    Verdict::Passed => "passed",
                    Verdict::Failed => "requirements unmet",
                    Verdict::Unverified => "unverified",
                };
                format!("{name} {state}")
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }

    pub fn recommendation(self) -> String {
        if self.qualifies() {
            "Native candidate qualified for integration review".into()
        } else {
            format!("Retain servoshell. {}", self.summary())
        }
    }
}

#[test]
fn every_gate_requires_native_evidence() {
    use Verdict::*;
    let ready = NativeReview {
        compatibility: Passed,
        isolation: Passed,
        performance: Passed,
        playback: Passed,
    };
    assert!(ready.qualifies());
    for v in [Unverified, Failed] {
        for review in [
            NativeReview {
                compatibility: v,
                ..ready
            },
            NativeReview {
                isolation: v,
                ..ready
            },
            NativeReview {
                performance: v,
                ..ready
            },
            NativeReview {
                playback: v,
                ..ready
            },
        ] {
            assert!(!review.qualifies());
            assert!(review.recommendation().starts_with("Retain servoshell"));
        }
    }
    assert!(!REVIEW.qualifies());
}
