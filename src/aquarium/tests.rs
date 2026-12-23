//! Unit tests for the ASCII Aquarium simulation engine, physics, rendering, and bug regressions.

use super::entities::{sanitize_alert_message, BiteParticleKind, DayLighting};
use super::spine::z_to_scale_idx;
use super::*;
use crate::jellyfish::{JellyfishSteerContext, JellyfishVariant, MAX_TENTACLE_SEGMENTS};
use crate::sharks::{SharkMode, SharkVariant};
use crate::species::FishSpecies;
use std::f32::consts::PI;

#[test]
fn initializes_ecosystem_and_updates_without_nan() {
    let mut aq = Aquarium::new(1920.0, 1080.0, 42);
    assert!(aq.fish_count() >= 10);
    for _ in 0..180 {
        aq.update(1.0 / 30.0);
    }
    for fish in &aq.fishes {
        assert!(fish.x.is_finite() && fish.y.is_finite());
        assert!(fish.x >= 0.0 && fish.x <= 1920.0);
        assert!(fish.y >= 0.0 && fish.y <= 1080.0);
    }
}

#[test]
fn fish_detects_and_consumes_dropped_food_and_spawns_ripple() {
    let mut aq = Aquarium::new(1280.0, 720.0, 7);
    let target_x = aq.fishes[0].x + 60.0;
    let target_y = aq.fishes[0].y;
    aq.drop_food_at(target_x, target_y, 1);
    assert_eq!(aq.food_count(), 1);
    assert_eq!(
        aq.water_ripples.len(),
        1,
        "Dropping food should spawn a translucent water ripple"
    );

    for _ in 0..240 {
        aq.update(1.0 / 30.0);
        if aq.food_count() == 0 {
            break;
        }
    }
    assert_eq!(
        aq.food_count(),
        0,
        "Nearby fish should swim to and eat food"
    );
    assert!(
        !aq.eat_popups.is_empty(),
        "Consuming food should spawn a floating ASCII eat popup"
    );

    for _ in 0..120 {
        aq.update(1.0 / 60.0);
    }
    assert!(
        aq.eat_popups.is_empty(),
        "Eat popups should fade out and clear after max_age"
    );
    assert!(
        aq.water_ripples.is_empty(),
        "Water ripples should expand and clear cleanly"
    );
}

#[test]
fn every_species_has_distinct_profile_valid_sprites_and_fluid_wave_rendering() {
    let mut aq = Aquarium::new(1920.0, 1080.0, 31415);
    for species in FishSpecies::ALL {
        let p = species.profile();
        assert!(!p.name.is_empty());
        assert!(p.base_speed > 0.0 && p.wave_amp > 0.0 && p.turn_duration > 0.0);
        assert!(p.depth_min >= 0.0 && p.depth_max <= 1.0 && p.depth_min < p.depth_max);
        assert!(!p.eat_words.is_empty());
        for facing in [true, false] {
            for frame in [0usize, 1usize] {
                for eating in [false, true] {
                    let lines = species.sprite(facing, frame, eating);
                    assert_eq!(lines.len(), species.line_count());
                    assert!(lines.iter().any(|l| !l.trim().is_empty()));
                }
            }
        }
        aq.spawn_fish_in_viewport(
            ViewportRect {
                left: 0.0,
                top: 0.0,
                right: 1920.0,
                bottom: 1080.0,
            },
            species,
        );
    }

    assert!(FishSpecies::Minnow.profile().base_speed > FishSpecies::Angelfish.profile().base_speed);
    assert!(FishSpecies::Betta.profile().wave_amp > FishSpecies::Minnow.profile().wave_amp);
    assert!(FishSpecies::ReefTang.profile().depth_max > FishSpecies::Minnow.profile().depth_max);

    for _ in 0..180 {
        aq.update(1.0 / 60.0);
    }
    let mut emitted = 0usize;
    aq.emit_draw_commands_for_viewport(
        ViewportRect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        },
        [
            (6.0, 11.0),
            (7.0, 14.0),
            (9.0, 18.0),
            (11.0, 21.0),
            (13.0, 25.0),
        ],
        true,
        |_x, _y, text, _rgb, alpha, scale_idx| {
            assert!(!text.is_empty());
            assert!(alpha > 0);
            assert!(scale_idx <= 4);
            emitted += 1;
        },
    );
    assert!(
        emitted > 100,
        "Undulating renderer should emit per-character glyphs"
    );
}

#[test]
fn alert_whale_tows_formatted_banner_and_exits() {
    let mut aq = Aquarium::new(1000.0, 700.0, 99);
    aq.push_alert("cargo build done\r\n");
    assert_eq!(aq.active_whale_count(), 1);
    assert_eq!(aq.active_whales[0].mood, AlertMood::Celebration);
    assert!(aq.active_whales[0]
        .banner_line
        .contains("[ OK | cargo build done ]"));
    assert!(aq.celebration_timer > 0.0);

    for _ in 0..600 {
        aq.update(1.0 / 30.0);
    }
    assert_eq!(
        aq.active_whale_count(),
        0,
        "Whale should swim cleanly offscreen"
    );
}

#[test]
fn high_dpi_whale_does_not_exit_prematurely() {
    let mut aq = Aquarium::new(1000.0, 700.0, 100);
    aq.set_mid_cell_width(20.0); // 200% DPI scaling
    aq.push_alert("long banner for high dpi check");
    assert_eq!(aq.active_whale_count(), 1);
    let chars = aq.active_whales[0].total_chars as f32;
    // Place whale so the tail end of banner is still on screen at 20px/char, though past 14px/char
    aq.active_whales[0].x = -(chars * 16.0);
    aq.update(1.0 / 60.0);
    assert_eq!(
        aq.active_whale_count(),
        1,
        "High-DPI whale must remain active until its scaled banner fully clears the left edge"
    );
}

#[test]
fn ipc_moods_trigger_error_enrage_and_break_alert() {
    let mut aq = Aquarium::new(1280.0, 720.0, 101);
    aq.push_alert("err: unit tests failed");
    assert_eq!(aq.active_whale_count(), 1);
    assert_eq!(aq.active_whales[0].mood, AlertMood::Error);
    assert!(aq.predators[0].enraged_timer > 0.0);

    aq.push_alert("break: drink water");
    assert_eq!(aq.active_whale_count(), 2);
    assert_eq!(aq.active_whales[1].mood, AlertMood::Break);
    assert!(aq.active_whales[1]
        .banner_line
        .contains("[ BREAK | drink water ]"));
}

#[test]
fn enraged_shark_does_not_slow_down_during_chase() {
    let mut aq = Aquarium::new(1600.0, 900.0, 202);
    let target_idx = aq
        .fishes
        .iter()
        .position(|f| f.species == FishSpecies::Minnow && !f.is_shiny)
        .expect("Minnow exists");
    aq.fishes[target_idx].x = 1200.0;
    aq.fishes[target_idx].y = 400.0;
    aq.fishes[target_idx].z = 0.85;

    let pred = &mut aq.predators[0];
    pred.variant = SharkVariant::BlueMako;
    pred.x = 600.0;
    pred.y = 400.0;
    pred.z = 0.85;
    pred.preferred_z = 0.85;
    pred.vx = 220.0;
    pred.vy = 0.0;
    pred.enraged_timer = 4.0;
    pred.state = PredatorState::Chase {
        target_idx,
        timer: 3.0,
    };

    aq.update(1.0 / 60.0);
    assert!(
        aq.predators[0].vx > 200.0,
        "Enraged BlueMako chasing prey should keep/boost chase velocity (got {})",
        aq.predators[0].vx
    );
}

#[test]
fn day_night_lighting_cursor_wildlife_and_multicolor_depth_work() {
    let day = DayLighting::for_hour(DayNightMode::Auto, 13.0);
    let dusk = DayLighting::for_hour(DayNightMode::Auto, 18.5);
    let night = DayLighting::for_hour(DayNightMode::Auto, 23.0);
    assert!(day.speed_mult > night.speed_mult);
    assert!(night.night_glow > day.night_glow);
    assert!(dusk.tint.0 > dusk.tint.2);

    let mut aq = Aquarium::new(1600.0, 900.0, 2027);
    assert!(!aq.planktons.is_empty(), "Should spawn drifting plankton");

    let minnow_idx = aq
        .fishes
        .iter()
        .position(|f| f.species == FishSpecies::Minnow)
        .expect("Minnow exists");
    aq.fishes[minnow_idx].x = 500.0;
    aq.fishes[minnow_idx].y = 300.0;
    aq.fishes[minnow_idx].vx = 0.0;
    aq.set_desktop_cursor(Some((470.0, 300.0)));
    aq.update(1.0 / 30.0);
    assert!(
        aq.fishes[minnow_idx].vx > 0.0,
        "Shy Minnow should gently dart away from desktop cursor"
    );

    let test_idx = aq
        .fishes
        .iter()
        .position(|f| f.species == FishSpecies::FancyKoi)
        .expect("FancyKoi exists");
    aq.fishes[test_idx].z = 0.90;
    aq.fishes[test_idx].preferred_z = 0.12;
    aq.fishes[test_idx].vz = -0.35;
    aq.fishes[test_idx].yaw = -PI * 0.45;
    let initial_scale = z_to_scale_idx(aq.fishes[test_idx].z);
    for _ in 0..40 {
        aq.update(1.0 / 60.0);
    }
    assert!(
        aq.fishes[test_idx].spine_z[0] < aq.fishes[test_idx].spine_z[7],
        "When swimming deeper away, head joint should be deeper (smaller) than trailing tail joint"
    );
    for _ in 0..140 {
        aq.update(1.0 / 60.0);
    }
    let final_scale = z_to_scale_idx(aq.fishes[test_idx].z);
    assert!(
        final_scale < initial_scale,
        "Fish swimming deeper into background should visibly shrink across perspective scales"
    );

    let mut saw_scales = [false; 5];
    let mut distinct_colors: Vec<Rgb> = Vec::new();
    aq.emit_draw_commands_for_viewport(
        ViewportRect {
            left: 0.0,
            top: 0.0,
            right: 1600.0,
            bottom: 900.0,
        },
        [
            (6.0, 11.0),
            (7.0, 14.0),
            (9.0, 18.0),
            (11.0, 21.0),
            (13.0, 25.0),
        ],
        true,
        |_x, _y, _text, rgb, _alpha, scale_idx| {
            saw_scales[scale_idx.min(4)] = true;
            if !distinct_colors.contains(&rgb) {
                distinct_colors.push(rgb);
            }
        },
    );
    assert!(
        saw_scales[0] && saw_scales[2] && saw_scales[4],
        "Should emit Far (0), Mid (2), and Near (4) perspective planes"
    );
    assert!(
        distinct_colors.len() >= 8,
        "Multicolor masks should emit rich distinct colors"
    );
}

#[test]
fn sanitize_strips_control_chars_and_clamps_long_text() {
    assert_eq!(sanitize_alert_message("  hello\t\nworld  "), "hello world");
    let long = "a".repeat(200);
    let sanitized = sanitize_alert_message(&long);
    assert!(sanitized.ends_with("..."));
    assert!(sanitized.len() <= 100);
}

#[test]
fn schooling_fish_populate_and_stay_valid() {
    let mut aq = Aquarium::new(1920.0, 1080.0, 123);
    let schooling_count = aq
        .fishes
        .iter()
        .filter(|f| f.species.is_schooling())
        .count();
    assert!(
        schooling_count >= 12,
        "Should spawn dense schools of Minnow and StarTetra"
    );

    for _ in 0..240 {
        aq.update(1.0 / 30.0);
    }
    for fish in &aq.fishes {
        assert!(fish.x.is_finite() && fish.y.is_finite());
    }
}

#[test]
fn predator_triggers_panic_flee_in_nearby_minnow_and_respects_3d_depth() {
    let mut aq = Aquarium::new(1600.0, 900.0, 55);
    assert_eq!(aq.predators.len(), 1);
    let shark_x = aq.predators[0].x;
    let shark_y = aq.predators[0].y;
    let shark_z = aq.predators[0].z;
    let minnow_idx = aq
        .fishes
        .iter()
        .position(|f| f.species == FishSpecies::Minnow)
        .expect("Minnow should exist");
    aq.fishes[minnow_idx].x = (shark_x + 60.0).min(1500.0);
    aq.fishes[minnow_idx].y = shark_y;
    aq.fishes[minnow_idx].z = shark_z;
    aq.fishes[minnow_idx].panic_timer = 0.0;

    aq.update(1.0 / 30.0);
    assert!(
        aq.fishes[minnow_idx].panic_timer > 0.0,
        "Minnow near predator shark on same depth plane should trigger panic flee reflex"
    );

    // A fish near the edge of 2D fear radius on the opposite depth wall should NOT panic
    aq.predators[0].z = 0.95;
    aq.predators[0].state = PredatorState::Patrol { scan_cooldown: 5.0 };
    aq.fishes[minnow_idx].x = (aq.predators[0].x + 210.0).min(1500.0);
    aq.fishes[minnow_idx].y = aq.predators[0].y;
    aq.fishes[minnow_idx].z = 0.05;
    aq.fishes[minnow_idx].panic_timer = 0.0;
    aq.update(1.0 / 30.0);
    assert_eq!(
        aq.fishes[minnow_idx].panic_timer, 0.0,
        "3D depth separation should keep far-plane fish calm when shark is near front glass"
    );

    aq.set_predator_enabled(false);
    assert!(aq.predators.is_empty());
}

#[test]
fn unified_dual_monitor_tank_allows_cross_monitor_swimming() {
    let secondary = ViewportRect {
        left: -2560.0,
        top: -130.0,
        right: 0.0,
        bottom: 1410.0,
    };
    let primary = ViewportRect {
        left: 0.0,
        top: 0.0,
        right: 1920.0,
        bottom: 1032.0,
    };
    let mut aq = Aquarium::new_with_viewports(vec![primary, secondary], 2026);
    assert!(
        aq.fish_count() >= 24,
        "Dual-monitor tank should scale fish count up"
    );
    assert_eq!(
        aq.predators.len(),
        2,
        "Wide dual-monitor tank should have 2 sharks"
    );

    aq.fishes[0].x = -40.0;
    aq.fishes[0].y = 400.0;
    aq.fishes[0].vx = 90.0;
    aq.fishes[0].preferred_dir_x = 1.0;

    for _ in 0..45 {
        aq.update(1.0 / 30.0);
    }
    assert!(
        aq.fishes[0].x > 0.0,
        "Fish should swim seamlessly across X=0 from secondary monitor to primary monitor"
    );
}

#[test]
fn reconfigure_viewports_shifts_spines_without_stretching() {
    let secondary = ViewportRect {
        left: -1920.0,
        top: 0.0,
        right: 0.0,
        bottom: 1080.0,
    };
    let primary = ViewportRect {
        left: 0.0,
        top: 0.0,
        right: 1920.0,
        bottom: 1080.0,
    };
    let mut aq = Aquarium::new_with_viewports(vec![primary, secondary], 2027);
    aq.fishes[0].x = -1200.0;
    aq.fishes[0].spine_x = [-1200.0; 8];
    aq.predators[0].x = -1000.0;
    aq.predators[0].spine_x = [-1000.0; 10];

    aq.reconfigure_viewports(vec![primary]);
    assert!(
        (aq.fishes[0].spine_x[0] - aq.fishes[0].x).abs() < 80.0,
        "Fish spine must shift with clamped fish position on viewport shrink"
    );
    assert!(
        (aq.predators[0].spine_x[0] - aq.predators[0].x).abs() < 260.0,
        "Predator spine must shift with clamped predator position on viewport shrink"
    );
}

#[test]
fn pomodoro_preserves_elapsed_on_redundant_enable_and_supports_custom_minutes() {
    let mut aq = Aquarium::new(1280.0, 720.0, 505);
    aq.set_pomodoro_minutes(25);
    aq.set_pomodoro_enabled(true);
    for _ in 0..60 {
        aq.tick_background_timers(2.0);
    }
    // Calling set_pomodoro_enabled(true) again (e.g. during rebuild_surfaces) must NOT reset timer
    aq.set_pomodoro_enabled(true);
    let rem = aq.pomodoro_remaining_secs().expect("pomodoro active");
    assert!(
        rem <= 25 * 60 - 119,
        "Redundant set_pomodoro_enabled(true) must preserve elapsed progress (rem={rem})"
    );
    aq.reset_pomodoro();
    assert_eq!(aq.pomodoro_remaining_secs(), Some(25 * 60));
}

#[test]
fn density_preset_adjusts_population_smoothly() {
    let mut aq = Aquarium::new(1920.0, 1080.0, 606);
    aq.set_density(DensityPreset::Lively);
    let lively_count = aq.fish_count();
    aq.set_density(DensityPreset::Calm);
    let calm_count = aq.fish_count();
    assert!(
        lively_count > calm_count && calm_count >= 10,
        "Lively ({lively_count}) should hold more fish than Calm ({calm_count})"
    );
}

#[test]
fn unified_whale_swims_across_all_monitors() {
    let secondary = ViewportRect {
        left: -2560.0,
        top: -130.0,
        right: 0.0,
        bottom: 1410.0,
    };
    let primary = ViewportRect {
        left: 0.0,
        top: 0.0,
        right: 1920.0,
        bottom: 1032.0,
    };
    let mut aq = Aquarium::new_with_viewports(vec![primary, secondary], 77);
    aq.push_alert("dual monitor whale");
    assert_eq!(aq.active_whale_count(), 1);
    assert!(aq.active_whales[0].x > 1920.0);

    let mut crossed_into_secondary = false;
    for _ in 0..1400 {
        aq.update(1.0 / 30.0);
        if let Some(w) = aq.active_whales.first() {
            if w.x < -100.0 {
                crossed_into_secondary = true;
            }
        }
    }
    assert!(
        crossed_into_secondary,
        "Whale should cross from primary into secondary monitor"
    );
    assert_eq!(
        aq.active_whale_count(),
        0,
        "Whale should exit past leftmost edge"
    );
}

#[test]
fn themes_provide_distinct_palettes() {
    assert_ne!(
        Theme::MatrixGreen.palette().whale,
        Theme::AmberTerminal.palette().whale
    );
    assert_ne!(
        Theme::AmberTerminal.palette().whale,
        Theme::OceanCyan.palette().whale
    );
    assert_ne!(
        FishSpecies::FancyKoi.colors(Theme::OceanCyan.index(), 0, false),
        FishSpecies::FancyKoi.colors(Theme::MatrixGreen.index(), 0, false)
    );
}

#[test]
fn zen_minimal_reduces_density_and_bubbles_stay_translucent() {
    let vp = ViewportRect {
        left: 0.0,
        top: 0.0,
        right: 1920.0,
        bottom: 1080.0,
    };
    let mut aq = Aquarium::new_with_viewports(vec![vp], 999);

    for _ in 0..90 {
        aq.update(1.0 / 30.0);
    }
    assert!(
        !aq.bubbles.is_empty(),
        "Ambient bubbles should still spawn along viewport bottom"
    );

    aq.bubbles.push(Bubble {
        x: 640.0,
        y: 400.0,
        vy: 30.0,
        wobble_phase: 0.0,
        age: 6.2,
        max_age: 10.0,
    });

    let cell_sizes = [
        (6.0, 10.0),
        (8.0, 13.0),
        (10.0, 16.0),
        (12.0, 19.0),
        (14.0, 23.0),
    ];
    let mut full_glyphs = 0usize;
    let mut saw_circle_bubble = false;
    aq.emit_draw_commands_for_viewport(vp, cell_sizes, true, |_x, _y, text, _rgb, alpha, scale| {
        full_glyphs += 1;
        if text == "○" {
            saw_circle_bubble = true;
            assert!(scale <= 2, "Bubble circle should never exceed mid scale 2");
            assert!(alpha <= 135, "Bubble alpha should stay softly translucent");
        }
        assert_ne!(
            text, "O",
            "Old heavy 'O' bubble should no longer be emitted"
        );
    });
    assert!(
        saw_circle_bubble,
        "Aged bubble should emit thin circle glyph '○'"
    );

    aq.set_tank_style(TankStyle::ZenMinimal);
    assert!(TankStyle::ZenMinimal.includes_species(FishSpecies::Minnow));
    assert!(TankStyle::ZenMinimal.includes_species(FishSpecies::StarTetra));
    assert!(TankStyle::ZenMinimal.includes_species(FishSpecies::Betta));
    assert!(!TankStyle::ZenMinimal.includes_species(FishSpecies::ReefTang));
    let mut zen_glyphs = 0usize;
    aq.emit_draw_commands_for_viewport(
        vp,
        cell_sizes,
        true,
        |_x, _y, _text, _rgb, _alpha, _scale| {
            zen_glyphs += 1;
        },
    );
    assert!(
        zen_glyphs > 30 && zen_glyphs * 10 < full_glyphs * 7,
        "ZenMinimal ({zen_glyphs}) should reduce visual clutter vs FullEcosystem ({full_glyphs}) while keeping flowing schools"
    );
}

#[test]
fn food_requires_visible_fish_mouth_contact() {
    let mut aq = Aquarium::new(1280.0, 720.0, 314);
    aq.set_tank_style(TankStyle::ZenMinimal);
    for f in &mut aq.fishes {
        if TankStyle::ZenMinimal.includes_species(f.species) {
            f.x = 1200.0;
            f.y = 600.0;
            f.spine_x = [1200.0; 8];
            f.spine_y = [600.0; 8];
        } else {
            f.x = 300.0;
            f.y = 300.0;
            f.z = 0.7;
            f.spine_x = [300.0; 8];
            f.spine_y = [300.0; 8];
        }
    }
    aq.foods.clear();
    aq.foods.push(FoodPellet {
        x: 300.0,
        y: 300.0,
        vy: 0.0,
        sway_phase: 0.0,
        age: 0.0,
        settled_time: 0.0,
        eaten: false,
    });
    aq.update(1.0 / 60.0);
    assert_eq!(
        aq.food_count(),
        1,
        "Hidden fish in ZenMinimal must never eat food invisibly"
    );

    let koi = aq
        .fishes
        .iter_mut()
        .find(|f| f.species == FishSpecies::FancyKoi)
        .expect("FancyKoi exists");
    koi.x = 260.0;
    koi.y = 300.0;
    koi.z = 0.7;
    koi.bob_amp = 0.0;
    koi.pitch = 0.0;
    koi.spine_x = [278.0; 8];
    koi.spine_y = [300.0; 8];
    aq.update(1.0 / 60.0);
    assert_eq!(
        aq.food_count(),
        1,
        "Fish whose mouth is still 22px away should not eat the pellet early"
    );
}

#[test]
fn shiny_fish_and_popup_stay_visible_and_aligned() {
    let mut aq = Aquarium::new(1280.0, 720.0, 2026);
    aq.set_tank_style(TankStyle::ZenMinimal);
    for _ in 0..8 {
        aq.spawn_shiny_fish();
        let last_fish = aq.fishes.last().expect("shiny fish spawned");
        assert!(
            TankStyle::ZenMinimal.includes_species(last_fish.species),
            "Shiny fish spawned in ZenMinimal must be a visible species"
        );
    }

    for _ in 0..25 {
        aq.update(1.0 / 60.0);
    }
    let popup = aq
        .eat_popups
        .iter()
        .rev()
        .find(|p| p.text == "*shiny!*")
        .expect("*shiny!* popup should exist");
    let tracked_idx = popup
        .follow_fish
        .expect("*shiny!* popup should track its fish");
    let fish = &aq.fishes[tracked_idx];
    assert!(
        (popup.x - fish.x).abs() < 1.5,
        "*shiny!* popup x={} should stay aligned above tracked fish x={}",
        popup.x,
        fish.x
    );
}

#[test]
fn shark_catches_eats_prey_and_spawns_bite_effects_and_respawn() {
    let mut aq = Aquarium::new(1280.0, 720.0, 9001);
    let initial_count = aq.fishes.len();
    let target_idx = aq
        .fishes
        .iter()
        .position(|f| f.species == FishSpecies::Minnow && !f.is_shiny)
        .expect("At least one non-shiny Minnow should exist");

    let (tx, ty, tz) = {
        let f = &aq.fishes[target_idx];
        (f.x, f.y, f.z)
    };
    let pred = &mut aq.predators[0];
    pred.yaw = 0.0;
    pred.facing_right = true;
    pred.turn_visual = 1.0;
    pred.z = tz;
    pred.preferred_z = tz;
    let (mx, my) = pred.mouth_pos();
    pred.x += tx - mx;
    pred.y += ty - my;
    pred.state = PredatorState::Chase {
        target_idx,
        timer: 2.5,
    };

    aq.update(1.0 / 60.0);

    assert_eq!(
        aq.fishes.len(),
        initial_count - 1,
        "Prey fish should be eaten and removed"
    );
    assert_eq!(
        aq.shark_meals_eaten, 1,
        "Shark meal counter should increment"
    );
    assert!(
        aq.predators[0].bite_timer > 0.5,
        "Shark should enter jaws-snap bite animation"
    );
    assert!(
        aq.bite_particles
            .iter()
            .any(|p| p.kind == BiteParticleKind::Spark)
            && aq
                .bite_particles
                .iter()
                .any(|p| p.kind == BiteParticleKind::Splash)
            && aq
                .bite_particles
                .iter()
                .any(|p| p.kind == BiteParticleKind::Bone),
        "Shark bite should spawn sparks, water splash, and sinking fishbone particles"
    );
    assert!(
        aq.eat_popups.iter().any(|p| p.color_override.is_some()),
        "Shark bite should spawn a colored chomp popup"
    );
    assert_eq!(
        aq.respawn_queue.len(),
        1,
        "Eaten fish should be queued for ecosystem respawn"
    );

    aq.set_predator_enabled(false);
    for _ in 0..260 {
        aq.update(0.05);
    }
    assert!(
        aq.fishes.len() >= initial_count,
        "Respawn queue should replenish eaten fish naturally"
    );
}

#[test]
fn shark_mouth_pos_aligns_with_5_line_jaw_rows() {
    let aq = Aquarium::new(1280.0, 720.0, 9005);
    let mut pred = aq.predators[0].clone();
    pred.x = 500.0;
    pred.y = 300.0;
    pred.z = 0.5;
    pred.bob_phase = 0.0;
    pred.pitch = 0.0;
    pred.yaw = 0.0;
    let (_mx, my) = pred.mouth_pos();
    // 5-line jaws sit ~13..18px below center y (not 30..40px from the legacy 7-line offset)
    let dy = my - pred.y;
    assert!(
        (10.0..=20.0).contains(&dy),
        "5-line shark mouth_y offset ({dy}px) should match rows 3-4 jaw position"
    );
}

#[test]
fn shark_does_not_eat_shiny_fish_or_hunt_in_zen_minimal() {
    let mut aq = Aquarium::new(1280.0, 720.0, 9002);
    let initial_count = aq.fishes.len();
    let target_idx = aq
        .fishes
        .iter()
        .position(|f| f.species == FishSpecies::Minnow)
        .expect("Minnow exists");
    aq.fishes[target_idx].is_shiny = true;
    let (tx, ty, tz) = (
        aq.fishes[target_idx].x,
        aq.fishes[target_idx].y,
        aq.fishes[target_idx].z,
    );
    let pred = &mut aq.predators[0];
    pred.yaw = 0.0;
    pred.turn_visual = 1.0;
    pred.z = tz;
    let (mx, my) = pred.mouth_pos();
    pred.x += tx - mx;
    pred.y += ty - my;
    pred.state = PredatorState::Chase {
        target_idx,
        timer: 2.0,
    };

    aq.update(1.0 / 60.0);
    assert_eq!(
        aq.fishes.len(),
        initial_count,
        "Shiny fish must be protected from shark"
    );
    assert_eq!(aq.shark_meals_eaten, 0);

    aq.fishes[target_idx].is_shiny = false;
    aq.set_tank_style(TankStyle::ZenMinimal);
    aq.update(1.0 / 60.0);
    assert_eq!(
        aq.fishes.len(),
        initial_count,
        "ZenMinimal must disable shark predation"
    );
    assert_eq!(aq.shark_meals_eaten, 0);
}

#[test]
fn shark_stalks_then_lunges_with_open_jaws_and_reduces_hunger_on_eat() {
    let mut aq = Aquarium::new(1280.0, 720.0, 9003);
    let target_idx = aq
        .fishes
        .iter()
        .position(|f| f.species == FishSpecies::Minnow && !f.is_shiny)
        .expect("Minnow should exist");

    for (i, fish) in aq.fishes.iter_mut().enumerate() {
        if i != target_idx {
            fish.x = 1150.0;
            fish.y = 120.0;
        }
    }
    aq.fishes[target_idx].x = 640.0;
    aq.fishes[target_idx].y = 320.0;
    let (tx, ty, tz) = (
        aq.fishes[target_idx].x,
        aq.fishes[target_idx].y,
        aq.fishes[target_idx].z,
    );
    {
        let pred = &mut aq.predators[0];
        pred.x = tx - 280.0;
        pred.y = ty;
        pred.z = tz;
        pred.preferred_z = tz;
        pred.yaw = 0.0;
        pred.facing_right = true;
        pred.hunger = 0.75;
        pred.state = PredatorState::Patrol {
            scan_cooldown: 0.01,
        };
    }

    aq.update(0.02);
    assert!(
        matches!(aq.predators[0].state, PredatorState::Stalk { .. }),
        "Hungry patrolling shark should enter Stalk before lunging"
    );

    if let PredatorState::Stalk {
        target_idx: tidx, ..
    } = aq.predators[0].state
    {
        let (fx, fy, fz) = (aq.fishes[tidx].x, aq.fishes[tidx].y, aq.fishes[tidx].z);
        let pred = &mut aq.predators[0];
        pred.x = fx - 140.0;
        pred.y = fy;
        pred.z = fz;
        pred.yaw = 0.0;
        pred.facing_right = true;
    }
    aq.update(0.02);
    assert!(
        matches!(aq.predators[0].state, PredatorState::Chase { .. }),
        "Stalking shark within strike window should explode into Chase"
    );

    if let PredatorState::Chase {
        target_idx: tidx, ..
    } = aq.predators[0].state
    {
        let (fx, fy, fz) = (aq.fishes[tidx].x, aq.fishes[tidx].y, aq.fishes[tidx].z);
        let pred = &mut aq.predators[0];
        pred.z = fz;
        pred.yaw = 0.0;
        pred.turn_visual = 1.0;
        let (mx, my) = pred.mouth_pos();
        pred.x += (fx - 80.0) - mx;
        pred.y += fy - my;
    }
    aq.update(1.0 / 60.0);
    assert!(
        aq.predators[0].jaws_open,
        "Shark should open jaws when closing into strike range"
    );

    if let PredatorState::Chase {
        target_idx: tidx, ..
    } = aq.predators[0].state
    {
        let (fx, fy, fz) = (aq.fishes[tidx].x, aq.fishes[tidx].y, aq.fishes[tidx].z);
        let pred = &mut aq.predators[0];
        pred.z = fz;
        pred.yaw = 0.0;
        pred.turn_visual = 1.0;
        let (mx, my) = pred.mouth_pos();
        pred.x += fx - mx;
        pred.y += (fy + 45.0) - my;
    }
    aq.update(1.0 / 60.0);
    assert_eq!(
        aq.shark_meals_eaten, 0,
        "Prey touching shark head or dorsal fin must not be eaten before reaching the jaws"
    );

    let hunger_before = aq.predators[0].hunger;
    if let PredatorState::Chase {
        target_idx: tidx, ..
    } = aq.predators[0].state
    {
        let (fx, fy, fz) = (aq.fishes[tidx].x, aq.fishes[tidx].y, aq.fishes[tidx].z);
        let pred = &mut aq.predators[0];
        pred.z = fz;
        pred.yaw = 0.0;
        pred.turn_visual = 1.0;
        let (mx, my) = pred.mouth_pos();
        pred.x += fx - mx;
        pred.y += fy - my;
    }
    aq.update(1.0 / 60.0);
    assert_eq!(aq.shark_meals_eaten, 1, "Shark should eat the prey");
    assert!(
        aq.predators[0].hunger < hunger_before - 0.5,
        "Shark hunger should drop significantly after eating"
    );
}

#[test]
fn all_shark_variants_have_5_line_sprites_and_mode_controls_work() {
    for &variant in &SharkVariant::ALL {
        for visual_right in [true, false] {
            for (lunging, jaws_open, biting) in [
                (false, false, false),
                (true, false, false),
                (true, true, false),
                (false, false, true),
            ] {
                for frame in [0usize, 1usize] {
                    let lines = variant.sprite(visual_right, lunging, jaws_open, biting, frame);
                    assert_eq!(
                        lines.len(),
                        5,
                        "Shark {:?} sprite should keep the compact 5-line anatomy",
                        variant
                    );
                    for (row_idx, line) in lines.iter().enumerate() {
                        assert_eq!(
                            line.chars().count(),
                            24,
                            "Shark {:?} row {} should be exactly 24 columns wide",
                            variant,
                            row_idx
                        );
                    }
                }
            }
        }
    }

    let mut aq = Aquarium::new(1280.0, 720.0, 9004);
    aq.set_shark_mode(SharkMode::Single(SharkVariant::BlueMako));
    assert_eq!(aq.predators[0].variant, SharkVariant::BlueMako);

    aq.cycle_shark_variant();
    assert_eq!(aq.predators[0].variant, SharkVariant::AbyssalNeon);
    assert_eq!(
        aq.shark_mode(),
        SharkMode::Single(SharkVariant::AbyssalNeon)
    );

    aq.set_shark_mode(SharkMode::Mixed);
    aq.spawn_extra_shark();
    assert_eq!(aq.predators.len(), 2);
    assert_ne!(
        aq.predators[0].variant, aq.predators[1].variant,
        "Mixed mode should pick distinct shark variants when adding extra sharks"
    );
}

#[test]
fn all_jellyfish_variants_have_valid_bells_and_palettes() {
    let default_ocean = Theme::OceanCyan.palette().jellyfish;
    let mut ocean_outers = Vec::new();

    for &variant in &JellyfishVariant::ALL {
        let prof = variant.profile();
        assert!((3..=4).contains(&prof.tentacle_count));
        assert!((4..=MAX_TENTACLE_SEGMENTS).contains(&prof.tentacle_segments));
        assert!(prof.pulse_freq_range.0 > 0.5 && prof.pulse_freq_range.1 > prof.pulse_freq_range.0);

        for state in 0..=2u8 {
            let bell = variant.bell_sprite(state);
            assert_eq!(bell.len(), 2);
            for (r, row) in bell.iter().enumerate() {
                assert_eq!(
                    row.chars().count(),
                    7,
                    "Jellyfish {:?} state {} row {} should be strictly 7 characters wide",
                    variant,
                    state,
                    r
                );
            }
        }

        let c_ocean = variant.colors(Theme::OceanCyan.index(), default_ocean);
        assert_ne!(c_ocean.bell_outer, c_ocean.bell_core);
        ocean_outers.push(c_ocean.bell_outer);

        let c_matrix = variant.colors(
            Theme::MatrixGreen.index(),
            Theme::MatrixGreen.palette().jellyfish,
        );
        let c_amber = variant.colors(
            Theme::AmberTerminal.index(),
            Theme::AmberTerminal.palette().jellyfish,
        );
        assert_ne!(c_matrix.bell_outer, c_amber.bell_outer);
    }

    for i in 0..ocean_outers.len() {
        for j in (i + 1)..ocean_outers.len() {
            assert_ne!(
                ocean_outers[i], ocean_outers[j],
                "Each jellyfish variant should have a distinct OceanCyan outer color"
            );
        }
    }
}

#[test]
fn jellyfish_pulse_glide_3d_drift_tentacle_trail_and_interactions() {
    let mut aq = Aquarium::new(1600.0, 900.0, 4242);
    aq.set_predator_enabled(false);
    assert_eq!(aq.jellyfishes.len(), 2);
    assert_ne!(
        aq.jellyfishes[0].variant, aq.jellyfishes[1].variant,
        "Spawned jellyfish should cycle across distinct variants"
    );

    let j = &mut aq.jellyfishes[0];
    j.x = 620.0;
    j.y = 420.0;
    j.z = 0.25;
    j.preferred_z = 0.72;
    j.tilt = 0.35;
    j.target_tilt = 0.35;
    j.pulse_phase = 1.4;
    for k in 0..MAX_TENTACLE_SEGMENTS {
        j.trail_x[k] = 620.0;
        j.trail_y[k] = 420.0 + (k as f32) * 7.0;
    }
    let start_x = j.x;
    let start_y = j.y;
    let start_z = j.z;

    for _ in 0..45 {
        aq.update(1.0 / 60.0);
    }

    let j_after = &aq.jellyfishes[0];
    assert!(j_after.x.is_finite() && j_after.y.is_finite() && j_after.z.is_finite());
    assert!(
        (j_after.x - start_x).abs() > 0.5 || (j_after.y - start_y).abs() > 0.5,
        "Jellyfish should glide smoothly in 2D during pulse-and-glide"
    );
    assert!(
        j_after.z > start_z,
        "Jellyfish should drift smoothly toward preferred_z in 3D"
    );
    assert!(
        j_after.trail_y[MAX_TENTACLE_SEGMENTS - 1] > j_after.y,
        "Trailing tentacle segments should follow below the bell"
    );

    let cursor_target = (j_after.x - 45.0, j_after.y);
    aq.set_desktop_cursor(Some(cursor_target));
    aq.update(1.0 / 30.0);
    assert!(
        aq.jellyfishes[0].ripple_timer > 0.5,
        "Nearby cursor should trigger jellyfish bioluminescent ripple"
    );

    aq.set_desktop_cursor(None);
    let jx = aq.jellyfishes[0].x;
    let jy = aq.jellyfishes[0].y;
    let jz = aq.jellyfishes[0].z;
    let minnow_idx = aq
        .fishes
        .iter()
        .position(|f| f.species == FishSpecies::Minnow)
        .expect("Minnow exists");
    for (fi, f) in aq.fishes.iter_mut().enumerate() {
        if fi != minnow_idx {
            f.x = 1520.0;
            f.y = 140.0;
        }
    }
    aq.jellyfishes[1].x = 1520.0;
    aq.jellyfishes[1].y = 140.0;
    aq.fishes[minnow_idx].x = jx + 22.0;
    aq.fishes[minnow_idx].y = jy + 24.0;
    aq.fishes[minnow_idx].z = jz;
    aq.fishes[minnow_idx].vx = 0.0;
    aq.fishes[minnow_idx].vy = 0.0;
    aq.fishes[minnow_idx].preferred_dir_x = 1.0;
    aq.update(1.0 / 30.0);
    assert!(
        aq.fishes[minnow_idx].vx > 0.0,
        "Small fish near jellyfish tentacles should gently veer away"
    );

    aq.set_jellyfish_enabled(false);
    assert!(aq.jellyfishes.is_empty());
    aq.set_jellyfish_enabled(true);
    assert_eq!(aq.jellyfishes.len(), 2);

    let p_crystal = JellyfishVariant::CrystalJelly.profile();
    let p_abyssal = JellyfishVariant::AbyssalComb.profile();
    assert!(p_crystal.max_speed > p_abyssal.max_speed);
    assert!(p_crystal.max_tilt > p_abyssal.max_tilt);
    assert!(p_crystal.cursor_response > 0.0 && p_abyssal.cursor_response < 0.0);
    assert!(p_abyssal.depth_band.0 > JellyfishVariant::MoonJelly.profile().depth_band.0);

    let steer_ctx = JellyfishSteerContext {
        time: 1.7,
        x: 500.0,
        y: 400.0,
        z: 0.4,
        vx: 6.0,
        vy: 4.0,
        preferred_y: 380.0,
        tilt: 0.25,
        pulse_phase: 1.2,
        drift_phase: 0.4,
        pausing: false,
    };
    let s_moon = JellyfishVariant::MoonJelly.custom_steer(&steer_ctx);
    let s_crystal = JellyfishVariant::CrystalJelly.custom_steer(&steer_ctx);
    assert!(s_moon.0.is_finite() && s_crystal.0.is_finite());
    assert_ne!(s_moon, s_crystal);

    aq.jellyfishes[0].variant = JellyfishVariant::CrystalJelly;
    aq.jellyfishes[0].x = 500.0;
    aq.jellyfishes[0].y = 400.0;
    aq.jellyfishes[0].vx = 0.0;
    aq.jellyfishes[0].vy = 0.0;
    aq.jellyfishes[0].tilt = 0.0;
    aq.jellyfishes[0].target_tilt = 0.0;
    aq.jellyfishes[0].tilt_timer = 5.0;
    aq.jellyfishes[0].drift_phase = 0.0;
    aq.jellyfishes[0].pulse_phase = 4.5;

    aq.jellyfishes[1].variant = JellyfishVariant::AbyssalComb;
    aq.jellyfishes[1].x = 1000.0;
    aq.jellyfishes[1].y = 400.0;
    aq.jellyfishes[1].vx = 0.0;
    aq.jellyfishes[1].vy = 0.0;
    aq.jellyfishes[1].tilt = 0.0;
    aq.jellyfishes[1].target_tilt = 0.0;
    aq.jellyfishes[1].tilt_timer = 5.0;
    aq.jellyfishes[1].drift_phase = 0.0;
    aq.jellyfishes[1].pulse_phase = 4.5;

    aq.set_desktop_cursor(Some((610.0, 400.0)));
    for _ in 0..8 {
        aq.update(1.0 / 30.0);
    }
    assert!(
        aq.jellyfishes[0].x > 500.0,
        "CrystalJelly should drift curiously toward nearby cursor at 110px"
    );

    aq.set_desktop_cursor(Some((1090.0, 400.0)));
    for _ in 0..8 {
        aq.update(1.0 / 30.0);
    }
    assert!(
        aq.jellyfishes[1].x < 1000.0,
        "AbyssalComb should shyly drift away from nearby cursor at 90px"
    );
}

#[test]
fn jellyfish_burst_evades_large_and_fast_fish_but_ignores_calm_minnow() {
    let mut aq = Aquarium::new(1600.0, 900.0, 4242);
    aq.set_predator_enabled(false);
    aq.set_desktop_cursor(None);

    let minnow_idx = aq
        .fishes
        .iter()
        .position(|f| f.species == FishSpecies::Minnow)
        .expect("Minnow exists");
    let large_idx = aq
        .fishes
        .iter()
        .position(|f| {
            matches!(
                f.species,
                FishSpecies::FancyKoi
                    | FishSpecies::Angelfish
                    | FishSpecies::ReefTang
                    | FishSpecies::Betta
            )
        })
        .expect("Large showcase fish exists");

    let park_all_fish_except = |aq: &mut Aquarium, keep: usize| {
        for (fi, f) in aq.fishes.iter_mut().enumerate() {
            if fi != keep {
                f.x = 1520.0;
                f.y = 140.0;
                f.z = 0.05;
                f.vx = 0.0;
                f.vy = 0.0;
            }
        }
    };

    aq.jellyfishes[1].x = 1520.0;
    aq.jellyfishes[1].y = 140.0;
    aq.jellyfishes[1].z = 0.05;

    park_all_fish_except(&mut aq, minnow_idx);
    {
        let j = &mut aq.jellyfishes[0];
        j.x = 700.0;
        j.y = 420.0;
        j.z = 0.45;
        j.preferred_z = 0.45;
        j.vx = 0.0;
        j.vy = 0.0;
        j.ripple_timer = 0.0;
    }
    {
        let f = &mut aq.fishes[minnow_idx];
        f.x = 665.0;
        f.y = 420.0;
        f.z = 0.45;
        f.preferred_z = 0.45;
        f.vx = 18.0;
        f.vy = 0.0;
        f.preferred_dir_x = 1.0;
    }
    aq.update(1.0 / 30.0);
    assert_eq!(
        aq.jellyfishes[0].ripple_timer, 0.0,
        "Calm slow minnow should not trigger jellyfish startle ripple"
    );

    park_all_fish_except(&mut aq, large_idx);
    let normal_max_speed = aq.jellyfishes[0].variant.profile().max_speed;
    {
        let j = &mut aq.jellyfishes[0];
        j.x = 700.0;
        j.y = 420.0;
        j.z = 0.45;
        j.preferred_z = 0.45;
        j.vx = 0.0;
        j.vy = 0.0;
        j.tilt = 0.0;
        j.target_tilt = 0.0;
        j.tilt_timer = 5.0;
        j.ripple_timer = 0.0;
    }
    {
        let f = &mut aq.fishes[large_idx];
        f.x = 655.0;
        f.y = 420.0;
        f.z = 0.45;
        f.preferred_z = 0.45;
        f.vx = 85.0;
        f.vy = 0.0;
        f.preferred_dir_x = 1.0;
    }

    let mut peak_speed = 0.0_f32;
    for _ in 0..20 {
        aq.fishes[large_idx].x = aq.jellyfishes[0].x - 24.0;
        aq.fishes[large_idx].y = aq.jellyfishes[0].y;
        aq.fishes[large_idx].z = aq.jellyfishes[0].z;
        aq.fishes[large_idx].vx = 110.0;
        aq.fishes[large_idx].vy = 0.0;
        aq.update(1.0 / 30.0);
        let spd = (aq.jellyfishes[0].vx.powi(2) + aq.jellyfishes[0].vy.powi(2)).sqrt();
        peak_speed = peak_speed.max(spd);
    }
    assert!(
        aq.jellyfishes[0].ripple_timer > 0.5,
        "Approaching large fish should trigger jellyfish startle ripple"
    );
    assert!(
        aq.jellyfishes[0].vx > 0.0,
        "Jellyfish should evade away from approaching large fish"
    );
    assert!(
        peak_speed > normal_max_speed,
        "Startled jellyfish burst speed ({peak_speed}) should exceed normal max_speed ({normal_max_speed})"
    );

    park_all_fish_except(&mut aq, minnow_idx);
    {
        let j = &mut aq.jellyfishes[0];
        j.x = 700.0;
        j.y = 420.0;
        j.z = 0.45;
        j.preferred_z = 0.45;
        j.vx = 0.0;
        j.vy = 0.0;
        j.tilt = 0.0;
        j.target_tilt = 0.0;
        j.tilt_timer = 5.0;
        j.ripple_timer = 0.0;
    }
    {
        let f = &mut aq.fishes[minnow_idx];
        f.x = 665.0;
        f.y = 420.0;
        f.z = 0.45;
        f.preferred_z = 0.45;
        f.vx = 115.0;
        f.vy = 0.0;
        f.preferred_dir_x = 1.0;
    }
    aq.update(1.0 / 30.0);
    assert!(
        aq.jellyfishes[0].ripple_timer > 0.4,
        "Fast darting minnow should startle jellyfish"
    );
    assert!(
        aq.jellyfishes[0].vx > 0.0,
        "Jellyfish should drift away from fast darting minnow"
    );
}
