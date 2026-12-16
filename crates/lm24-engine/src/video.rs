//! Video settings: resolution, V-Sync, frame limiter and UI scale.
//!
//! Pure Rust, without a GPU: this is only the configuration, applied by `lm24-app`.
//!
//! Improvements over the original: it draws at 640×480 with UI coordinates fixed in pixels and has
//! no frame limit. Here any resolution is accepted, the UI scales with it
//! ([`ConfigVideo::ui_scale`], [`ConfigVideo::ui`]), and V-Sync and the frame limiter can be
//! configured.

use std::fmt;

/// Screen height of the original (640×480): the reference of the UI scale.
pub const UI_ORIGINAL_HEIGHT: f32 = 480.0;

/// Minimum accepted width.
pub const MINIMUM_WIDTH: u32 = 320;

/// Minimum accepted height.
pub const MINIMUM_HEIGHT: u32 = 200;

/// Largest accepted side (16 K).
pub const MAXIMUM_SIDE: u32 = 16_384;

/// Highest accepted frame limit.
pub const FPS_MAXIMUM_LIMIT: u32 = 1000;

/// Common resolutions (16:9 and 4:3) offered by the menu. The list supported by the GPU comes from
/// `lm24-app`.
pub const COMMON_RESOLUTIONS: &[(u32, u32)] = &[
    (640, 480),
    (800, 600),
    (1024, 768),
    (1280, 720),
    (1280, 800),
    (1366, 768),
    (1600, 900),
    (1920, 1080),
    (1920, 1200),
    (2560, 1440),
    (3440, 1440),
    (3840, 2160),
];

/// A resolution in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}

impl Resolution {
    /// The original's resolution (640×480).
    pub const ORIGINAL: Self = Self {
        width: 640,
        height: 480,
    };

    /// A new resolution.
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Whether it is within the accepted limits.
    pub fn is_valid(&self) -> bool {
        (MINIMUM_WIDTH..=MAXIMUM_SIDE).contains(&self.width)
            && (MINIMUM_HEIGHT..=MAXIMUM_SIDE).contains(&self.height)
    }
}

impl fmt::Display for Resolution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}", self.width, self.height)
    }
}

/// What can be wrong in the configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoError {
    /// The resolution is out of range.
    InvalidResolution {
        width: u32,
        height: u32,
    },
    /// The frame limit is 0 or above the maximum.
    InvalidLimit {
        limit: u32,
    },
}

impl fmt::Display for VideoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VideoError::InvalidResolution { width, height } => write!(
                f,
                "resolution {width}x{height} out of range ({MINIMUM_WIDTH}x{MINIMUM_HEIGHT} to {MAXIMUM_SIDE}x{MAXIMUM_SIDE})"
            ),
            VideoError::InvalidLimit { limit } => write!(
                f,
                "frame limit {limit} outside 1..={FPS_MAXIMUM_LIMIT}"
            ),
        }
    }
}

impl std::error::Error for VideoError {}

/// The video configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigVideo {
    /// Render target size (the window can be larger: `lm24-app` scales).
    pub resolution: Resolution,
    /// V-Sync on or off.
    pub vsync: bool,
    /// Frame limiter, separate from V-Sync: `None` = no limit.
    pub fps_limit: Option<u32>,
}

impl Default for ConfigVideo {
    /// Start-up configuration: 1280×720, V-Sync on, no frame limit, nearest filtering.
    fn default() -> Self {
        Self {
            resolution: Resolution::new(1280, 720),
            vsync: true,
            fps_limit: None,
        }
    }
}

impl ConfigVideo {
    /// The original's configuration (640×480, no V-Sync or limiter), for parity checks.
    pub fn from_original() -> Self {
        Self {
            resolution: Resolution::ORIGINAL,
            vsync: false,
            fps_limit: None,
        }
    }

    /// A configuration with a resolution and the defaults for the rest.
    pub fn with_resolution(width: u32, height: u32) -> Self {
        Self {
            resolution: Resolution::new(width, height),
            ..Self::default()
        }
    }

    /// Validates the configuration (called before applying it).
    pub fn validate(&self) -> Result<(), VideoError> {
        if !self.resolution.is_valid() {
            return Err(VideoError::InvalidResolution {
                width: self.resolution.width,
                height: self.resolution.height,
            });
        }
        if let Some(l) = self.fps_limit {
            if l == 0 || l > FPS_MAXIMUM_LIMIT {
                return Err(VideoError::InvalidLimit { limit: l });
            }
        }
        Ok(())
    }

    /// UI scale: the factor that makes the original's pixel coordinates (640×480) fit this
    /// resolution. The reference is the height.
    pub fn ui_scale(&self) -> f32 {
        self.resolution.height as f32 / UI_ORIGINAL_HEIGHT
    }

    /// Interval between frames set by the limiter (`None` = no limit).
    pub fn frame_interval(&self) -> Option<f32> {
        self.fps_limit
            .filter(|l| *l > 0)
            .map(|l| 1.0 / l as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_config_is_valid_and_ui_scale_and_from_height() {
        let cfg = ConfigVideo::default();
        cfg.validate().expect("the default must be valid");
        assert_eq!(cfg.resolution, Resolution::new(1280, 720));
        assert!(cfg.vsync);
        assert_eq!(cfg.fps_limit, None);
        assert!((cfg.ui_scale() - 1.5).abs() < 1e-6, "720/480 = 1,5");

        let orig = ConfigVideo::from_original();
        orig.validate().unwrap();
        assert_eq!(orig.ui_scale(), 1.0);

        let uhd = ConfigVideo::with_resolution(3840, 2160);
        assert!((uhd.ui_scale() - 4.5).abs() < 1e-6);
    }

    #[test]
    fn validation_catches_resolutions_and_limits_hands() {
        assert_eq!(
            ConfigVideo::with_resolution(0, 480).validate(),
            Err(VideoError::InvalidResolution {
                width: 0,
                height: 480
            })
        );
        assert_eq!(
            ConfigVideo::with_resolution(640, 0).validate(),
            Err(VideoError::InvalidResolution {
                width: 640,
                height: 0
            })
        );
        assert!(ConfigVideo::with_resolution(20_000, 480).validate().is_err());
        assert!(ConfigVideo::with_resolution(320, 200).validate().is_ok());

        let mut cfg = ConfigVideo::default();
        cfg.fps_limit = Some(0);
        assert_eq!(cfg.validate(), Err(VideoError::InvalidLimit { limit: 0 }));
        cfg.fps_limit = Some(FPS_MAXIMUM_LIMIT + 1);
        assert!(cfg.validate().is_err());
        cfg.fps_limit = Some(144);
        cfg.validate().unwrap();

        for (l, a) in COMMON_RESOLUTIONS {
            let r = Resolution::new(*l, *a);
            assert!(r.is_valid(), "{r} should not be in the list");
        }
    }
}
