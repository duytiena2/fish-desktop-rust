//! Modular predator shark variants built on the classic 7-line Asciiquarium anatomical
//! silhouette (curved dorsal fin, asymmetric caudal tail, breathing gill slits, subtle
//! pectoral fin stroke, and animated serrated jaws), with 5 distinct colorways & hunting styles:
//! - `GreatWhite`: classic steel-grey apex predator (balanced)
//! - `Hammerhead`: sea-green radar hunter with extended scan range & agile circling stalk
//! - `TigerShark`: larger striped ambush predator (`|||`) with patient stalk & heavy momentum
//! - `BlueMako`: cobalt torpedo speedster (`»`) with explosive intercept burst
//! - `AbyssalNeon`: stealthy deep-sea bioluminescent shark (`✦`) glowing vividly at night

#![cfg_attr(not(windows), allow(dead_code))]

use crate::species::{Rgb, SpeciesColors};

/// Available predator shark species / visual variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharkVariant {
    GreatWhite,
    Hammerhead,
    TigerShark,
    BlueMako,
    AbyssalNeon,
}

impl SharkVariant {
    pub const ALL: [SharkVariant; 5] = [
        SharkVariant::GreatWhite,
        SharkVariant::Hammerhead,
        SharkVariant::TigerShark,
        SharkVariant::BlueMako,
        SharkVariant::AbyssalNeon,
    ];

    pub fn next(self) -> Self {
        match self {
            SharkVariant::GreatWhite => SharkVariant::Hammerhead,
            SharkVariant::Hammerhead => SharkVariant::TigerShark,
            SharkVariant::TigerShark => SharkVariant::BlueMako,
            SharkVariant::BlueMako => SharkVariant::AbyssalNeon,
            SharkVariant::AbyssalNeon => SharkVariant::GreatWhite,
        }
    }

    pub fn profile(self) -> SharkProfile {
        match self {
            SharkVariant::GreatWhite => SharkProfile {
                length_scale: 1.00,
                patrol_speed: 66.0,
                stalk_speed: 88.0,
                chase_speed: 188.0,
                burst_speed: 232.0,
                scan_radius: 520.0,
                stealth_fear_mult: 0.62,
                orbit_speed: 1.15,
                hunger_rate: 0.038,
                bite_recoil_vx: 0.78,
            },
            SharkVariant::Hammerhead => SharkProfile {
                length_scale: 0.96,
                patrol_speed: 70.0,
                stalk_speed: 96.0,
                chase_speed: 196.0,
                burst_speed: 240.0,
                scan_radius: 620.0,
                stealth_fear_mult: 0.58,
                orbit_speed: 1.50,
                hunger_rate: 0.042,
                bite_recoil_vx: 0.80,
            },
            SharkVariant::TigerShark => SharkProfile {
                length_scale: 1.12,
                patrol_speed: 58.0,
                stalk_speed: 82.0,
                chase_speed: 178.0,
                burst_speed: 224.0,
                scan_radius: 500.0,
                stealth_fear_mult: 0.56,
                orbit_speed: 0.95,
                hunger_rate: 0.032,
                bite_recoil_vx: 0.85,
            },
            SharkVariant::BlueMako => SharkProfile {
                length_scale: 0.92,
                patrol_speed: 82.0,
                stalk_speed: 108.0,
                chase_speed: 226.0,
                burst_speed: 278.0,
                scan_radius: 560.0,
                stealth_fear_mult: 0.66,
                orbit_speed: 1.35,
                hunger_rate: 0.048,
                bite_recoil_vx: 0.84,
            },
            SharkVariant::AbyssalNeon => SharkProfile {
                length_scale: 1.02,
                patrol_speed: 64.0,
                stalk_speed: 90.0,
                chase_speed: 202.0,
                burst_speed: 248.0,
                scan_radius: 580.0,
                stealth_fear_mult: 0.48,
                orbit_speed: 1.25,
                hunger_rate: 0.040,
                bite_recoil_vx: 0.80,
            },
        }
    }

    /// Resolve variant-specific multicolor palette adapted to current theme and state.
    pub fn colors(
        self,
        theme_idx: usize,
        default_body: Rgb,
        default_lunge: Rgb,
        biting: bool,
        excited: bool,
    ) -> SpeciesColors {
        if biting {
            return match self {
                SharkVariant::AbyssalNeon => SpeciesColors {
                    body: (255, 84, 196),
                    accent: (128, 255, 248),
                    fin: (255, 68, 136),
                    eye: (255, 255, 255),
                },
                _ => SpeciesColors {
                    body: (255, 92, 88),
                    accent: (255, 224, 176),
                    fin: (255, 58, 58),
                    eye: (255, 255, 240),
                },
            };
        }

        // Preserve monochrome terminal readability for MatrixGreen (0) & AmberTerminal (1)
        if theme_idx == 0 {
            return match (self, excited) {
                (_, true) => SpeciesColors {
                    body: default_lunge,
                    accent: (168, 255, 190),
                    fin: (210, 255, 130),
                    eye: (240, 255, 240),
                },
                (SharkVariant::GreatWhite, false) => SpeciesColors {
                    body: default_body,
                    accent: (120, 228, 152),
                    fin: (152, 244, 176),
                    eye: (236, 255, 242),
                },
                (SharkVariant::Hammerhead, false) => SpeciesColors {
                    body: (146, 248, 192),
                    accent: (94, 212, 148),
                    fin: (176, 255, 212),
                    eye: (245, 255, 232),
                },
                (SharkVariant::TigerShark, false) => SpeciesColors {
                    body: (192, 244, 142),
                    accent: (102, 188, 92),
                    fin: (158, 232, 128),
                    eye: (250, 255, 210),
                },
                (SharkVariant::BlueMako, false) => SpeciesColors {
                    body: (118, 255, 224),
                    accent: (82, 218, 196),
                    fin: (168, 255, 236),
                    eye: (255, 255, 255),
                },
                (SharkVariant::AbyssalNeon, false) => SpeciesColors {
                    body: (132, 255, 172),
                    accent: (208, 255, 122),
                    fin: (96, 244, 212),
                    eye: (255, 255, 220),
                },
            };
        }

        if theme_idx == 1 {
            return match (self, excited) {
                (_, true) => SpeciesColors {
                    body: default_lunge,
                    accent: (255, 210, 148),
                    fin: (255, 108, 64),
                    eye: (255, 252, 224),
                },
                (SharkVariant::GreatWhite, false) => SpeciesColors {
                    body: default_body,
                    accent: (224, 156, 78),
                    fin: (248, 178, 92),
                    eye: (255, 246, 214),
                },
                (SharkVariant::Hammerhead, false) => SpeciesColors {
                    body: (246, 178, 86),
                    accent: (196, 128, 54),
                    fin: (255, 206, 118),
                    eye: (255, 252, 218),
                },
                (SharkVariant::TigerShark, false) => SpeciesColors {
                    body: (255, 158, 56),
                    accent: (176, 92, 28),
                    fin: (238, 134, 42),
                    eye: (255, 244, 196),
                },
                (SharkVariant::BlueMako, false) => SpeciesColors {
                    body: (255, 212, 118),
                    accent: (224, 162, 68),
                    fin: (255, 232, 156),
                    eye: (255, 255, 240),
                },
                (SharkVariant::AbyssalNeon, false) => SpeciesColors {
                    body: (255, 118, 72),
                    accent: (255, 224, 112),
                    fin: (255, 156, 86),
                    eye: (255, 255, 235),
                },
            };
        }

        // OceanCyan (vivid naturalistic + bioluminescent palettes)
        if excited {
            return match self {
                SharkVariant::BlueMako => SpeciesColors {
                    body: (98, 212, 255),
                    accent: (212, 246, 255),
                    fin: (255, 118, 118),
                    eye: (255, 255, 236),
                },
                SharkVariant::AbyssalNeon => SpeciesColors {
                    body: (206, 112, 255),
                    accent: (108, 255, 244),
                    fin: (255, 92, 186),
                    eye: (255, 255, 255),
                },
                SharkVariant::TigerShark => SpeciesColors {
                    body: (255, 152, 92),
                    accent: (146, 112, 82),
                    fin: (255, 98, 78),
                    eye: (255, 248, 212),
                },
                _ => SpeciesColors {
                    body: default_lunge,
                    accent: (255, 192, 160),
                    fin: (255, 86, 86),
                    eye: (255, 252, 224),
                },
            };
        }

        match self {
            SharkVariant::GreatWhite => SpeciesColors {
                body: default_body,
                accent: (128, 174, 212),
                fin: (146, 194, 232),
                eye: (250, 255, 255),
            },
            SharkVariant::Hammerhead => SpeciesColors {
                body: (144, 206, 192),
                accent: (98, 162, 152),
                fin: (176, 232, 214),
                eye: (255, 246, 188),
            },
            SharkVariant::TigerShark => SpeciesColors {
                body: (196, 182, 146),
                accent: (116, 108, 86),
                fin: (162, 150, 118),
                eye: (255, 238, 172),
            },
            SharkVariant::BlueMako => SpeciesColors {
                body: (86, 182, 255),
                accent: (172, 228, 255),
                fin: (52, 138, 238),
                eye: (246, 255, 255),
            },
            SharkVariant::AbyssalNeon => SpeciesColors {
                body: (148, 118, 246),
                accent: (98, 248, 236),
                fin: (212, 118, 255),
                eye: (148, 255, 248),
            },
        }
    }

    /// Classic 7-line Asciiquarium-inspired directional sprites (35 columns).
    ///
    /// Tail column alignment stays locked across frames so the 60 FPS 3D spine wave handles
    /// all tail undulation without any 1-column snapping; frame alternation smoothly animates
    /// breathing gill slits (`(((` <-> `( (`), pectoral fin balance (`\__)` <-> `\__/`),
    /// subtle tail-tip flex, and jaws snapping.
    pub fn sprite(
        self,
        visual_right: bool,
        lunging: bool,
        jaws_open: bool,
        biting: bool,
        anim_frame: usize,
    ) -> &'static [&'static str] {
        let f = anim_frame & 1;
        match self {
            SharkVariant::GreatWhite => {
                if biting {
                    return match (visual_right, f) {
                        (true, 0) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,_                 (    `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~     (((         ◉  `-.",
                            "    /    ___..---~~\\  \\_____, |XXX|",
                            "   /__.-~           \\__)      `---'",
                        ],
                        (true, _) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,-                 (    `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~     ( (         ◉  `-.",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-'           \\__/      \\^^^/",
                        ],
                        (false, 0) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 _,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            ".-'  ◉         )))     ~..-` .-'   ",
                            "|XXX| ,____/  /~~---..___    \\     ",
                            "`---'      (__/           ~-.__\\   ",
                        ],
                        (false, _) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 -,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            ".-'  ◉         ) )     ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      \\__/           '-.__\\   ",
                        ],
                    };
                }
                if jaws_open || lunging {
                    return match (visual_right, jaws_open, f) {
                        (true, true, 0) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,_                 (    `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~     (((         ◉  `-.",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-~           \\__)      \\^^^/",
                        ],
                        (true, true, _) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,-                 (    `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~     ( (         ◉  `-.",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-'           \\__/      \\^^^/",
                        ],
                        (false, true, 0) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 _,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            ".-'  ◉         )))     ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      (__/           ~-.__\\   ",
                        ],
                        (false, true, _) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 -,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            ".-'  ◉         ) )     ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      \\__/           '-.__\\   ",
                        ],
                        (true, false, 0) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,_                 (    `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~     (((         ◉  `-.",
                            "    /    ___..---~~\\  \\_____, /VV_'",
                            "   /__.-~           \\__)           ",
                        ],
                        (true, false, _) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,-                 (    `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~     ( (         ◉  `-.",
                            "    /    ___..---~~\\  \\_____, /VV_'",
                            "   /__.-'           \\__/           ",
                        ],
                        (false, false, 0) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 _,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            ".-'  ◉         )))     ~..-` .-'   ",
                            "`_VV\\ ,____/  /~~---..___    \\     ",
                            "           (__/           ~-.__\\   ",
                        ],
                        (false, false, _) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 -,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            ".-'  ◉         ) )     ~..-` .-'   ",
                            "`_VV\\ ,____/  /~~---..___    \\     ",
                            "           \\__/           '-.__\\   ",
                        ],
                    };
                }
                match (visual_right, f) {
                    (true, 0) => &[
                        "                      __           ",
                        "                     ( `\\          ",
                        " ,_                 (    `\\        ",
                        " \\ `-.      __.---~~       `--._   ",
                        "  `-. `~-..~     (((         ◉  `-.",
                        "    /    ___..---~~\\  \\_____, ===_'",
                        "   /__.-~           \\__)           ",
                    ],
                    (true, _) => &[
                        "                      __           ",
                        "                     ( `\\          ",
                        " ,-                 (    `\\        ",
                        " \\ `-.      __.---~~       `--._   ",
                        "  `-. `~-..~     ( (         ◉  `-.",
                        "    /    ___..---~~\\  \\_____, ===_'",
                        "   /__.-'           \\__/           ",
                    ],
                    (false, 0) => &[
                        "           __                      ",
                        "         /' )                      ",
                        "       /'    )                 _,  ",
                        "   _.--'       ~~---.__      .-' / ",
                        ".-'  ◉         )))     ~..-` .-'   ",
                        "`_=== ,____/  /~~---..___    \\     ",
                        "           (__/           ~-.__\\   ",
                    ],
                    (false, _) => &[
                        "           __                      ",
                        "         /' )                      ",
                        "       /'    )                 -,  ",
                        "   _.--'       ~~---.__      .-' / ",
                        ".-'  ◉         ) )     ~..-` .-'   ",
                        "`_=== ,____/  /~~---..___    \\     ",
                        "           \\__/           '-.__\\   ",
                    ],
                }
            }
            SharkVariant::Hammerhead => {
                if biting {
                    return match (visual_right, f) {
                        (true, 0) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,_                 (    `\\      ◉ ",
                            " \\ `-.      __.---~~       `--._═╣ ",
                            "  `-. `~-..~     (((          ═══╣ ",
                            "    /    ___..---~~\\  \\_____, |XXX|",
                            "   /__.-~           \\__)      `---'",
                        ],
                        (true, _) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,-                 (    `\\      ◉ ",
                            " \\ `-.      __.---~~       `--._═╣ ",
                            "  `-. `~-..~     ( (          ═══╣ ",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-'           \\__/      \\^^^/",
                        ],
                        (false, 0) => &[
                            "           __                      ",
                            "         /' )                      ",
                            " ◉     /'    )                 _,  ",
                            " ╠═_.--'       ~~---.__      .-' / ",
                            " ╠═══          )))     ~..-` .-'   ",
                            "|XXX| ,____/  /~~---..___    \\     ",
                            "`---'      (__/           ~-.__\\   ",
                        ],
                        (false, _) => &[
                            "           __                      ",
                            "         /' )                      ",
                            " ◉     /'    )                 -,  ",
                            " ╠═_.--'       ~~---.__      .-' / ",
                            " ╠═══          ) )     ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      \\__/           '-.__\\   ",
                        ],
                    };
                }
                if jaws_open {
                    return match (visual_right, f) {
                        (true, 0) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,_                 (    `\\      ◉ ",
                            " \\ `-.      __.---~~       `--._═╣ ",
                            "  `-. `~-..~     (((          ═══╣ ",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-~           \\__)      \\^^^/",
                        ],
                        (true, _) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,-                 (    `\\      ◉ ",
                            " \\ `-.      __.---~~       `--._═╣ ",
                            "  `-. `~-..~     ( (          ═══╣ ",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-'           \\__/      \\^^^/",
                        ],
                        (false, 0) => &[
                            "           __                      ",
                            "         /' )                      ",
                            " ◉     /'    )                 _,  ",
                            " ╠═_.--'       ~~---.__      .-' / ",
                            " ╠═══          )))     ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      (__/           ~-.__\\   ",
                        ],
                        (false, _) => &[
                            "           __                      ",
                            "         /' )                      ",
                            " ◉     /'    )                 -,  ",
                            " ╠═_.--'       ~~---.__      .-' / ",
                            " ╠═══          ) )     ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      \\__/           '-.__\\   ",
                        ],
                    };
                }
                match (visual_right, f) {
                    (true, 0) => &[
                        "                      __           ",
                        "                     ( `\\          ",
                        " ,_                 (    `\\      ◉ ",
                        " \\ `-.      __.---~~       `--._═╣ ",
                        "  `-. `~-..~     (((          ═══╣ ",
                        "    /    ___..---~~\\  \\_____, ===_'",
                        "   /__.-~           \\__)           ",
                    ],
                    (true, _) => &[
                        "                      __           ",
                        "                     ( `\\          ",
                        " ,-                 (    `\\      ◉ ",
                        " \\ `-.      __.---~~       `--._═╣ ",
                        "  `-. `~-..~     ( (          ═══╣ ",
                        "    /    ___..---~~\\  \\_____, ===_'",
                        "   /__.-'           \\__/           ",
                    ],
                    (false, 0) => &[
                        "           __                      ",
                        "         /' )                      ",
                        " ◉     /'    )                 _,  ",
                        " ╠═_.--'       ~~---.__      .-' / ",
                        " ╠═══          )))     ~..-` .-'   ",
                        "`_=== ,____/  /~~---..___    \\     ",
                        "           (__/           ~-.__\\   ",
                    ],
                    (false, _) => &[
                        "           __                      ",
                        "         /' )                      ",
                        " ◉     /'    )                 -,  ",
                        " ╠═_.--'       ~~---.__      .-' / ",
                        " ╠═══          ) )     ~..-` .-'   ",
                        "`_=== ,____/  /~~---..___    \\     ",
                        "           \\__/           '-.__\\   ",
                    ],
                }
            }
            SharkVariant::TigerShark => {
                if biting {
                    return match (visual_right, f) {
                        (true, 0) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,_                 (    `\\        ",
                            " \\ `-.      __.---~~| | |  `--._   ",
                            "  `-. `~-..~ ||| (((         ◉  `-.",
                            "    /    ___..---~~\\  \\_____, |XXX|",
                            "   /__.-~           \\__)      `---'",
                        ],
                        (true, _) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,-                 (    `\\        ",
                            " \\ `-.      __.---~~| | |  `--._   ",
                            "  `-. `~-..~ ||| ( (         ◉  `-.",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-'           \\__/      \\^^^/",
                        ],
                        (false, 0) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 _,  ",
                            "   _.--'  | | |~~---.__      .-' / ",
                            ".-'  ◉         ))) ||| ~..-` .-'   ",
                            "|XXX| ,____/  /~~---..___    \\     ",
                            "`---'      (__/           ~-.__\\   ",
                        ],
                        (false, _) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 -,  ",
                            "   _.--'  | | |~~---.__      .-' / ",
                            ".-'  ◉         ) ) ||| ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      \\__/           '-.__\\   ",
                        ],
                    };
                }
                if jaws_open {
                    return match (visual_right, f) {
                        (true, 0) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,_                 (    `\\        ",
                            " \\ `-.      __.---~~| | |  `--._   ",
                            "  `-. `~-..~ ||| (((         ◉  `-.",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-~           \\__)      \\^^^/",
                        ],
                        (true, _) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,-                 (    `\\        ",
                            " \\ `-.      __.---~~| | |  `--._   ",
                            "  `-. `~-..~ ||| ( (         ◉  `-.",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-'           \\__/      \\^^^/",
                        ],
                        (false, 0) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 _,  ",
                            "   _.--'  | | |~~---.__      .-' / ",
                            ".-'  ◉         ))) ||| ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      (__/           ~-.__\\   ",
                        ],
                        (false, _) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 -,  ",
                            "   _.--'  | | |~~---.__      .-' / ",
                            ".-'  ◉         ) ) ||| ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      \\__/           '-.__\\   ",
                        ],
                    };
                }
                match (visual_right, f) {
                    (true, 0) => &[
                        "                      __           ",
                        "                     ( `\\          ",
                        " ,_                 (    `\\        ",
                        " \\ `-.      __.---~~| | |  `--._   ",
                        "  `-. `~-..~ ||| (((         ◉  `-.",
                        "    /    ___..---~~\\  \\_____, ===_'",
                        "   /__.-~           \\__)           ",
                    ],
                    (true, _) => &[
                        "                      __           ",
                        "                     ( `\\          ",
                        " ,-                 (    `\\        ",
                        " \\ `-.      __.---~~| | |  `--._   ",
                        "  `-. `~-..~ ||| ( (         ◉  `-.",
                        "    /    ___..---~~\\  \\_____, ===_'",
                        "   /__.-'           \\__/           ",
                    ],
                    (false, 0) => &[
                        "           __                      ",
                        "         /' )                      ",
                        "       /'    )                 _,  ",
                        "   _.--'  | | |~~---.__      .-' / ",
                        ".-'  ◉         ))) ||| ~..-` .-'   ",
                        "`_=== ,____/  /~~---..___    \\     ",
                        "           (__/           ~-.__\\   ",
                    ],
                    (false, _) => &[
                        "           __                      ",
                        "         /' )                      ",
                        "       /'    )                 -,  ",
                        "   _.--'  | | |~~---.__      .-' / ",
                        ".-'  ◉         ) ) ||| ~..-` .-'   ",
                        "`_=== ,____/  /~~---..___    \\     ",
                        "           \\__/           '-.__\\   ",
                    ],
                }
            }
            SharkVariant::BlueMako => {
                if biting {
                    return match (visual_right, f) {
                        (true, 0) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,_                 (    `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~     (((         ◉  `» ",
                            "    /    ___..---~~\\  \\_____, |XXX|",
                            "   /__.-~           \\__)      `---'",
                        ],
                        (true, _) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,-                 (    `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~     ( (         ◉  `» ",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-'           \\__/      \\^^^/",
                        ],
                        (false, 0) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 _,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            " «'  ◉         )))     ~..-` .-'   ",
                            "|XXX| ,____/  /~~---..___    \\     ",
                            "`---'      (__/           ~-.__\\   ",
                        ],
                        (false, _) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 -,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            " «'  ◉         ) )     ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      \\__/           '-.__\\   ",
                        ],
                    };
                }
                if jaws_open {
                    return match (visual_right, f) {
                        (true, 0) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,_                 (    `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~     (((         ◉  `» ",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-~           \\__)      \\^^^/",
                        ],
                        (true, _) => &[
                            "                      __           ",
                            "                     ( `\\          ",
                            " ,-                 (    `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~     ( (         ◉  `» ",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-'           \\__/      \\^^^/",
                        ],
                        (false, 0) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 _,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            " «'  ◉         )))     ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      (__/           ~-.__\\   ",
                        ],
                        (false, _) => &[
                            "           __                      ",
                            "         /' )                      ",
                            "       /'    )                 -,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            " «'  ◉         ) )     ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      \\__/           '-.__\\   ",
                        ],
                    };
                }
                match (visual_right, f) {
                    (true, 0) => &[
                        "                      __           ",
                        "                     ( `\\          ",
                        " ,_                 (    `\\        ",
                        " \\ `-.      __.---~~       `--._   ",
                        "  `-. `~-..~     (((         ◉  `» ",
                        "    /    ___..---~~\\  \\_____, ===_'",
                        "   /__.-~           \\__)           ",
                    ],
                    (true, _) => &[
                        "                      __           ",
                        "                     ( `\\          ",
                        " ,-                 (    `\\        ",
                        " \\ `-.      __.---~~       `--._   ",
                        "  `-. `~-..~     ( (         ◉  `» ",
                        "    /    ___..---~~\\  \\_____, ===_'",
                        "   /__.-'           \\__/           ",
                    ],
                    (false, 0) => &[
                        "           __                      ",
                        "         /' )                      ",
                        "       /'    )                 _,  ",
                        "   _.--'       ~~---.__      .-' / ",
                        " «'  ◉         )))     ~..-` .-'   ",
                        "`_=== ,____/  /~~---..___    \\     ",
                        "           (__/           ~-.__\\   ",
                    ],
                    (false, _) => &[
                        "           __                      ",
                        "         /' )                      ",
                        "       /'    )                 -,  ",
                        "   _.--'       ~~---.__      .-' / ",
                        " «'  ◉         ) )     ~..-` .-'   ",
                        "`_=== ,____/  /~~---..___    \\     ",
                        "           \\__/           '-.__\\   ",
                    ],
                }
            }
            SharkVariant::AbyssalNeon => {
                if biting {
                    return match (visual_right, f) {
                        (true, 0) => &[
                            "                      ✦_           ",
                            "                     ( `\\          ",
                            " ,_                 (  ✦ `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~ · · (((   ·     ◉  `-.",
                            "    /    ___..---~~\\  \\_____, |XXX|",
                            "   /__.-~           \\__)      `---'",
                        ],
                        (true, _) => &[
                            "                      ✦_           ",
                            "                     ( `\\          ",
                            " ,-                 (  ✦ `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~ · · ( (   ·     ◉  `-.",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-'           \\__/      \\^^^/",
                        ],
                        (false, 0) => &[
                            "           _✦                      ",
                            "         /' )                      ",
                            "       /' ✦  )                 _,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            ".-'  ◉     ·   ))) · · ~..-` .-'   ",
                            "|XXX| ,____/  /~~---..___    \\     ",
                            "`---'      (__/           ~-.__\\   ",
                        ],
                        (false, _) => &[
                            "           _✦                      ",
                            "         /' )                      ",
                            "       /' ✦  )                 -,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            ".-'  ◉     ·   ) ) · · ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      \\__/           '-.__\\   ",
                        ],
                    };
                }
                if jaws_open {
                    return match (visual_right, f) {
                        (true, 0) => &[
                            "                      ✦_           ",
                            "                     ( `\\          ",
                            " ,_                 (  ✦ `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~ · · (((   ·     ◉  `-.",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-~           \\__)      \\^^^/",
                        ],
                        (true, _) => &[
                            "                      ✦_           ",
                            "                     ( `\\          ",
                            " ,-                 (  ✦ `\\        ",
                            " \\ `-.      __.---~~       `--._   ",
                            "  `-. `~-..~ · · ( (   ·     ◉  `-.",
                            "    /    ___..---~~\\  \\_____, /VVV\\",
                            "   /__.-'           \\__/      \\^^^/",
                        ],
                        (false, 0) => &[
                            "           _✦                      ",
                            "         /' )                      ",
                            "       /' ✦  )                 _,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            ".-'  ◉     ·   ))) · · ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      (__/           ~-.__\\   ",
                        ],
                        (false, _) => &[
                            "           _✦                      ",
                            "         /' )                      ",
                            "       /' ✦  )                 -,  ",
                            "   _.--'       ~~---.__      .-' / ",
                            ".-'  ◉     ·   ) ) · · ~..-` .-'   ",
                            "/VVV\\ ,____/  /~~---..___    \\     ",
                            "\\^^^/      \\__/           '-.__\\   ",
                        ],
                    };
                }
                match (visual_right, f) {
                    (true, 0) => &[
                        "                      ✦_           ",
                        "                     ( `\\          ",
                        " ,_                 (  ✦ `\\        ",
                        " \\ `-.      __.---~~       `--._   ",
                        "  `-. `~-..~ · · (((   ·     ◉  `-.",
                        "    /    ___..---~~\\  \\_____, ===_'",
                        "   /__.-~           \\__)           ",
                    ],
                    (true, _) => &[
                        "                      ✦_           ",
                        "                     ( `\\          ",
                        " ,-                 (  ✦ `\\        ",
                        " \\ `-.      __.---~~       `--._   ",
                        "  `-. `~-..~ · · ( (   ·     ◉  `-.",
                        "    /    ___..---~~\\  \\_____, ===_'",
                        "   /__.-'           \\__/           ",
                    ],
                    (false, 0) => &[
                        "           _✦                      ",
                        "         /' )                      ",
                        "       /' ✦  )                 _,  ",
                        "   _.--'       ~~---.__      .-' / ",
                        ".-'  ◉     ·   ))) · · ~..-` .-'   ",
                        "`_=== ,____/  /~~---..___    \\     ",
                        "           (__/           ~-.__\\   ",
                    ],
                    (false, _) => &[
                        "           _✦                      ",
                        "         /' )                      ",
                        "       /' ✦  )                 -,  ",
                        "   _.--'       ~~---.__      .-' / ",
                        ".-'  ◉     ·   ) ) · · ~..-` .-'   ",
                        "`_=== ,____/  /~~---..___    \\     ",
                        "           \\__/           '-.__\\   ",
                    ],
                }
            }
        }
    }
}

/// Physical & behavioral hunting profile per shark species.
#[derive(Debug, Clone, Copy)]
pub struct SharkProfile {
    pub length_scale: f32,
    pub patrol_speed: f32,
    pub stalk_speed: f32,
    pub chase_speed: f32,
    pub burst_speed: f32,
    pub scan_radius: f32,
    pub stealth_fear_mult: f32,
    pub orbit_speed: f32,
    pub hunger_rate: f32,
    pub bite_recoil_vx: f32,
}

/// User-selectable shark species mode persisted in `config.ini` and tray menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharkMode {
    /// Automatically mixes distinct shark variants across active sharks.
    Mixed,
    /// Lock all active sharks to one specific species.
    Single(SharkVariant),
}

impl SharkMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SharkMode::Mixed => "mixed",
            SharkMode::Single(SharkVariant::GreatWhite) => "great_white",
            SharkMode::Single(SharkVariant::Hammerhead) => "hammerhead",
            SharkMode::Single(SharkVariant::TigerShark) => "tiger",
            SharkMode::Single(SharkVariant::BlueMako) => "mako",
            SharkMode::Single(SharkVariant::AbyssalNeon) => "abyssal",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "mixed" | "random" | "all" => Some(SharkMode::Mixed),
            "great_white" | "greatwhite" | "white" | "default" => {
                Some(SharkMode::Single(SharkVariant::GreatWhite))
            }
            "hammerhead" | "hammer" => Some(SharkMode::Single(SharkVariant::Hammerhead)),
            "tiger" | "tiger_shark" | "tigershark" => {
                Some(SharkMode::Single(SharkVariant::TigerShark))
            }
            "mako" | "blue_mako" | "bluemako" => Some(SharkMode::Single(SharkVariant::BlueMako)),
            "abyssal" | "abyssal_neon" | "neon" | "cyber" => {
                Some(SharkMode::Single(SharkVariant::AbyssalNeon))
            }
            _ => None,
        }
    }
}
