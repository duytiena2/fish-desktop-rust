//! Modular fish species definitions.
//!
//! Each species lives in its own file with:
//! - `PROFILE`: physical, ecological, and wave-animation traits (`SpeciesProfile`)
//! - `sprite(...)`: directional animated ASCII frames (normal + eating)
//! - `custom_steer(...)`: species-specific steering personality (hovering, darting, reef weaving, etc.)
//!
//! Dispatch uses a zero-cost `enum FishSpecies` (no heap allocation, no dynamic dispatch).

#![allow(dead_code)]

mod angelfish;
mod betta;
mod classic;
mod fancy_koi;
mod minnow;
mod reef_tang;
mod star_tetra;

/// RGB color tuple `(r, g, b)`.
pub type Rgb = (u8, u8, u8);

/// Semantic color role of each glyph inside a fish or predator sprite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorRole {
    Body,
    Accent,
    Fin,
    Eye,
}

/// Multi-part color palette enabling realistic multi-colored fish (e.g. Koi, Betta, Tang).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeciesColors {
    pub body: Rgb,
    pub accent: Rgb,
    pub fin: Rgb,
    pub eye: Rgb,
}

impl SpeciesColors {
    #[inline]
    pub fn pick(self, role: ColorRole) -> Rgb {
        match role {
            ColorRole::Body => self.body,
            ColorRole::Accent => self.accent,
            ColorRole::Fin => self.fin,
            ColorRole::Eye => self.eye,
        }
    }
}

/// Classify a Unicode/ASCII sprite character into its anatomical color role.
#[inline]
pub fn classify_glyph_role(ch: char) -> ColorRole {
    match ch {
        '◉' | '●' | '•' | '°' | 'º' | 'o' | 'O' | '*' => ColorRole::Eye,
        '◣' | '◢' | '◤' | '◥' | '▶' | '◀' | '▷' | '◁' | '▸' | '◂' | '≈' | '~' | '»' | '«' | '>'
        | '<' | '╱' | '╲' | '/' | '\\' => ColorRole::Fin,
        '(' | ')' | '‹' | '›' => ColorRole::Accent,
        _ => ColorRole::Body,
    }
}

/// Complete swimming, ecological, and spine-wave profile for one fish species.
#[derive(Debug, Clone, Copy)]
pub struct SpeciesProfile {
    pub name: &'static str,
    /// Preferred cruise speed in px/s.
    pub base_speed: f32,
    /// Speed multiplier when chasing food.
    pub chase_speed_mult: f32,
    /// Speed multiplier when panicking / fleeing predator.
    pub panic_speed_mult: f32,
    /// Whether this species forms tight synchronized schools.
    pub is_schooling: bool,
    /// Boids neighbor detection radius (px).
    pub neighbor_radius: f32,
    /// Personal space radius for same-species separation (px).
    pub separation_radius: f32,
    /// Boids velocity alignment weight.
    pub alignment_weight: f32,
    /// Boids flock cohesion weight.
    pub cohesion_weight: f32,
    /// Radius at which a predator triggers flee reflex (px).
    pub fear_radius: f32,
    /// Flee acceleration burst strength.
    pub flee_burst: f32,
    /// Radius at which fish notices sinking food pellets (px).
    pub food_detect_radius: f32,
    /// Steering responsiveness when chasing food.
    pub food_agility: f32,
    /// Preferred vertical water column band `[0.0 = top, 1.0 = bottom]`.
    pub depth_min: f32,
    pub depth_max: f32,
    /// Spine traveling-wave frequency (rad/s at base cruise speed).
    pub wave_freq: f32,
    /// Maximum vertical tail undulation amplitude (px).
    pub wave_amp: f32,
    /// Number of sine cycles along the body length from head to tail.
    pub wave_cycles: f32,
    /// Exponent controlling wave growth from head (0) to tail (1).
    /// Higher values keep the head steady and whip the tail; lower values ripple the whole body.
    pub wave_power: f32,
    /// Burst-and-glide forward surge strength tied to tail-beat phase (0.0 = silky glide, 0.35 = snappy tail kick).
    pub burst_glide: f32,
    /// Max vertical pitch offset (px) between head and tail when climbing/diving.
    pub max_pitch_px: f32,
    /// How fast the fish rotates smoothly when reversing horizontal direction (seconds).
    pub turn_duration: f32,
    /// Steering responsiveness when casually cruising.
    pub cruise_responsiveness: f32,
    /// Range of seconds between wandering direction/depth updates.
    pub wander_interval: (f32, f32),
    /// Probability of voluntarily reversing cruise direction on wander tick.
    pub reverse_chance: f32,
    /// Ambient vertical bobbing frequency and amplitude (px).
    pub bob_freq: (f32, f32),
    pub bob_amp: (f32, f32),
    /// Reaction to desktop mouse cursor: negative = shy scatter, positive = curious approach.
    pub cursor_affinity: f32,
    /// Floating ASCII words popped when this species eats a pellet.
    pub eat_words: &'static [&'static str],
}

/// Read-only snapshot passed to a species' custom steering hook.
#[derive(Debug, Clone, Copy)]
pub struct SwimContext {
    pub time: f32,
    pub swim_phase: f32,
    pub bob_phase: f32,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub preferred_dir_x: f32,
    pub chasing_food: bool,
    pub fleeing: bool,
}

/// Distinct ASCII fish species with unique profiles, sprites, and swimming personalities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FishSpecies {
    Classic,
    StarTetra,
    Minnow,
    Angelfish,
    ReefTang,
    FancyKoi,
    Betta,
}

impl FishSpecies {
    pub const ALL: [FishSpecies; 7] = [
        FishSpecies::Classic,
        FishSpecies::StarTetra,
        FishSpecies::Minnow,
        FishSpecies::Angelfish,
        FishSpecies::ReefTang,
        FishSpecies::FancyKoi,
        FishSpecies::Betta,
    ];

    pub fn from_index(idx: usize) -> Self {
        Self::ALL[idx % Self::ALL.len()]
    }

    #[inline]
    pub fn profile(self) -> &'static SpeciesProfile {
        match self {
            FishSpecies::Classic => &classic::PROFILE,
            FishSpecies::StarTetra => &star_tetra::PROFILE,
            FishSpecies::Minnow => &minnow::PROFILE,
            FishSpecies::Angelfish => &angelfish::PROFILE,
            FishSpecies::ReefTang => &reef_tang::PROFILE,
            FishSpecies::FancyKoi => &fancy_koi::PROFILE,
            FishSpecies::Betta => &betta::PROFILE,
        }
    }

    #[inline]
    pub fn base_speed(self) -> f32 {
        self.profile().base_speed
    }

    #[inline]
    pub fn max_speed(self) -> f32 {
        let p = self.profile();
        p.base_speed * p.chase_speed_mult
    }

    #[inline]
    pub fn is_schooling(self) -> bool {
        self.profile().is_schooling
    }

    #[inline]
    pub fn fear_radius(self) -> f32 {
        self.profile().fear_radius
    }

    #[inline]
    pub fn sprite(self, facing_right: bool, frame: usize, eating: bool) -> &'static [&'static str] {
        match self {
            FishSpecies::Classic => classic::sprite(facing_right, frame, eating),
            FishSpecies::StarTetra => star_tetra::sprite(facing_right, frame, eating),
            FishSpecies::Minnow => minnow::sprite(facing_right, frame, eating),
            FishSpecies::Angelfish => angelfish::sprite(facing_right, frame, eating),
            FishSpecies::ReefTang => reef_tang::sprite(facing_right, frame, eating),
            FishSpecies::FancyKoi => fancy_koi::sprite(facing_right, frame, eating),
            FishSpecies::Betta => betta::sprite(facing_right, frame, eating),
        }
    }

    #[inline]
    pub fn line_count(self) -> usize {
        match self {
            FishSpecies::Classic => classic::LINE_COUNT,
            FishSpecies::StarTetra => star_tetra::LINE_COUNT,
            FishSpecies::Minnow => minnow::LINE_COUNT,
            FishSpecies::Angelfish => angelfish::LINE_COUNT,
            FishSpecies::ReefTang => reef_tang::LINE_COUNT,
            FishSpecies::FancyKoi => fancy_koi::LINE_COUNT,
            FishSpecies::Betta => betta::LINE_COUNT,
        }
    }

    #[inline]
    pub fn approx_char_width(self) -> usize {
        match self {
            FishSpecies::Classic => classic::CHAR_WIDTH,
            FishSpecies::StarTetra => star_tetra::CHAR_WIDTH,
            FishSpecies::Minnow => minnow::CHAR_WIDTH,
            FishSpecies::Angelfish => angelfish::CHAR_WIDTH,
            FishSpecies::ReefTang => reef_tang::CHAR_WIDTH,
            FishSpecies::FancyKoi => fancy_koi::CHAR_WIDTH,
            FishSpecies::Betta => betta::CHAR_WIDTH,
        }
    }

    /// Resolve realistic multi-part colors for this species under a given theme (`0=Matrix, 1=Amber, 2=Ocean`).
    pub fn colors(self, theme_idx: usize, variant: usize, shiny: bool) -> SpeciesColors {
        if shiny {
            return match theme_idx {
                0 => SpeciesColors {
                    body: (224, 255, 210),
                    accent: (120, 255, 168),
                    fin: (244, 255, 132),
                    eye: (255, 255, 255),
                },
                1 => SpeciesColors {
                    body: (255, 246, 200),
                    accent: (255, 220, 96),
                    fin: (255, 252, 160),
                    eye: (255, 255, 255),
                },
                _ => SpeciesColors {
                    body: (255, 248, 220),
                    accent: (255, 218, 92),
                    fin: (255, 170, 232),
                    eye: (255, 255, 255),
                },
            };
        }

        match theme_idx {
            // Matrix Green phosphor shades
            0 => match self {
                FishSpecies::Classic => SpeciesColors {
                    body: (0, 255, 112),
                    accent: (104, 255, 168),
                    fin: (0, 216, 86),
                    eye: (230, 255, 238),
                },
                FishSpecies::StarTetra => SpeciesColors {
                    body: (48, 255, 136),
                    accent: (144, 255, 186),
                    fin: (176, 255, 112),
                    eye: (242, 255, 196),
                },
                FishSpecies::Minnow => SpeciesColors {
                    body: (96, 255, 160),
                    accent: (64, 236, 128),
                    fin: (158, 255, 138),
                    eye: (235, 255, 242),
                },
                FishSpecies::Angelfish => SpeciesColors {
                    body: (150, 255, 190),
                    accent: (64, 230, 128),
                    fin: (204, 255, 164),
                    eye: (248, 255, 248),
                },
                FishSpecies::ReefTang => SpeciesColors {
                    body: (24, 232, 108),
                    accent: (116, 255, 164),
                    fin: (196, 255, 96),
                    eye: (244, 255, 232),
                },
                FishSpecies::FancyKoi => SpeciesColors {
                    body: (204, 255, 216),
                    accent: (44, 248, 120),
                    fin: (156, 255, 112),
                    eye: (255, 255, 236),
                },
                FishSpecies::Betta => SpeciesColors {
                    body: (56, 255, 168),
                    accent: (132, 255, 196),
                    fin: (198, 255, 132),
                    eye: (245, 255, 245),
                },
            },
            // Amber CRT phosphor shades
            1 => match self {
                FishSpecies::Classic => SpeciesColors {
                    body: (255, 182, 24),
                    accent: (255, 218, 96),
                    fin: (255, 142, 28),
                    eye: (255, 248, 214),
                },
                FishSpecies::StarTetra => SpeciesColors {
                    body: (255, 198, 56),
                    accent: (255, 232, 128),
                    fin: (255, 128, 42),
                    eye: (255, 250, 216),
                },
                FishSpecies::Minnow => SpeciesColors {
                    body: (255, 214, 92),
                    accent: (255, 184, 48),
                    fin: (255, 234, 152),
                    eye: (255, 252, 230),
                },
                FishSpecies::Angelfish => SpeciesColors {
                    body: (255, 228, 148),
                    accent: (255, 176, 48),
                    fin: (255, 206, 98),
                    eye: (255, 254, 236),
                },
                FishSpecies::ReefTang => SpeciesColors {
                    body: (255, 152, 28),
                    accent: (255, 196, 68),
                    fin: (255, 232, 112),
                    eye: (255, 250, 220),
                },
                FishSpecies::FancyKoi => SpeciesColors {
                    body: (255, 238, 190),
                    accent: (255, 116, 36),
                    fin: (255, 192, 64),
                    eye: (255, 254, 235),
                },
                FishSpecies::Betta => SpeciesColors {
                    body: (255, 178, 48),
                    accent: (255, 216, 112),
                    fin: (255, 120, 62),
                    eye: (255, 250, 224),
                },
            },
            // Ocean Cyan rich realistic multi-color species palettes
            _ => match self {
                FishSpecies::Classic => {
                    if variant & 1 == 0 {
                        SpeciesColors {
                            body: (0, 229, 255),
                            accent: (108, 250, 255),
                            fin: (36, 240, 210),
                            eye: (246, 255, 255),
                        }
                    } else {
                        SpeciesColors {
                            body: (64, 236, 255),
                            accent: (152, 252, 255),
                            fin: (110, 246, 196),
                            eye: (255, 252, 220),
                        }
                    }
                }
                FishSpecies::StarTetra => SpeciesColors {
                    body: (46, 196, 255),
                    accent: (0, 246, 255),
                    fin: (255, 112, 126),
                    eye: (255, 242, 128),
                },
                FishSpecies::Minnow => SpeciesColors {
                    body: (186, 238, 255),
                    accent: (116, 226, 255),
                    fin: (196, 255, 196),
                    eye: (255, 255, 255),
                },
                FishSpecies::Angelfish => SpeciesColors {
                    body: (224, 244, 255),
                    accent: (104, 206, 255),
                    fin: (255, 224, 128),
                    eye: (255, 255, 242),
                },
                FishSpecies::ReefTang => {
                    if variant & 1 == 0 {
                        // Blue Tang (Dory): royal blue body + bright yellow fins
                        SpeciesColors {
                            body: (56, 168, 255),
                            accent: (114, 214, 255),
                            fin: (255, 226, 72),
                            eye: (250, 255, 255),
                        }
                    } else {
                        // Yellow Tang: golden yellow body + coral-orange fins
                        SpeciesColors {
                            body: (255, 220, 74),
                            accent: (255, 240, 140),
                            fin: (255, 152, 76),
                            eye: (255, 255, 255),
                        }
                    }
                }
                FishSpecies::FancyKoi => {
                    // Kohaku Koi: ivory white body + vermilion orange-red pattern + warm gold fins
                    SpeciesColors {
                        body: (248, 246, 238),
                        accent: (255, 96, 62),
                        fin: (255, 176, 84),
                        eye: (255, 244, 178),
                    }
                }
                FishSpecies::Betta => {
                    // Halfmoon Betta: turquoise body + electric violet scales + magenta-pink silk veil tail
                    SpeciesColors {
                        body: (40, 228, 218),
                        accent: (178, 134, 255),
                        fin: (255, 118, 212),
                        eye: (246, 255, 255),
                    }
                }
            },
        }
    }

    /// Species-specific steering force `(ax, ay)` layered onto core aquarium physics.
    #[inline]
    pub fn custom_steer(self, ctx: &SwimContext) -> (f32, f32) {
        match self {
            FishSpecies::Classic => classic::custom_steer(ctx),
            FishSpecies::StarTetra => star_tetra::custom_steer(ctx),
            FishSpecies::Minnow => minnow::custom_steer(ctx),
            FishSpecies::Angelfish => angelfish::custom_steer(ctx),
            FishSpecies::ReefTang => reef_tang::custom_steer(ctx),
            FishSpecies::FancyKoi => fancy_koi::custom_steer(ctx),
            FishSpecies::Betta => betta::custom_steer(ctx),
        }
    }
}
