//! The yellow arrows of screen 13 (*Championship*, `FUN_10051370`): with unread e-mails and *View
//! E-mails* selected (`DAT_101e2fa4 > 0` and `DAT_101f3568 == 1`), the original draws 3 arrows on
//! each side pointing at it, and the strongest one moves inwards.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use lm24_data::f24::{ChannelOrder, F24Image};
use lm24_data::frontend_flows::{sprite_per_id, ResourceKind};
use lm24_engine::frontend::{self, Menus};

use crate::menus::{menus_area, Backgrounds, AppMenus, MenuRoot};

/// The initial strengths of the 3 arrows of each side (`DAT_101e02c4`), from the inner to the outer
/// one.
pub const INITIAL_FORCES: [u8; 3] = [0xff, 0x9b, 0x37];
/// The `x` of the left and right arrows (the inner one first).
pub const XS: [(i32, i32); 3] = [(185, 420), (160, 445), (135, 470)];
/// The `y` of all of them.
pub const Y: i32 = 230;
/// The sprites: the left one (pointing right) and the right one.
pub const SPRITES: (u16, u16) = (80, 81);
/// The time between two rotations of the strengths.
pub const STEP: f32 = 0.1;

/// Are the arrows shown? (screen 13, unread e-mails and *View E-mails* selected.)
pub fn show_arrows(menus: &Menus) -> bool {
    menus.screen == frontend::CHAMPIONSHIP_SEASON
        && menus.block().selected == 1
        && menus.by_read_from_13 > 0
}

/// The alpha of a strength: `strength / 256` (`FUN_10014800`: `dst += ((src - dst) * alpha) >> 8`),
/// not `/ 255`.
pub fn arrow_alpha(force: u8) -> f32 {
    f32::from(force) / 256.0
}

/// A frame of `dt` seconds: the clock and the strengths after it.
pub fn advance(clock: f32, forces: [u8; 3], dt: f32) -> (f32, [u8; 3]) {
    let r = clock + dt;
    if r > STEP {
        (0.0, [forces[1], forces[2], forces[0]])
    } else {
        (r, forces)
    }
}

/// An arrow of screen 13 (`i` 0..3 on the left, 3..6 on the right).
#[derive(Component, Debug, Clone, Copy)]
pub struct ArrowDo13(pub usize);

#[derive(Default)]
pub struct ArrowState {
    /// The images (left, right) and the size, read once.
    images: Option<Option<(Handle<Image>, Handle<Image>, Vec2)>>,
    clock: f32,
    forces: Option<[u8; 3]>,
    visible: bool,
}

impl ArrowState {
    /// A frame with the arrows visible: the clock and the strengths only advance then, and never
    /// reset.
    fn advance_visible(&mut self, dt: f32) -> [u8; 3] {
        let (r, f) = advance(self.clock, self.forces.unwrap_or(INITIAL_FORCES), dt);
        self.clock = r;
        self.forces = Some(f);
        f
    }
}

/// The sprite image with transparent black (the strength goes in the tint).
fn sprite_image(
    backgrounds: &Backgrounds,
    id: u16,
    images: &mut Assets<Image>,
) -> Option<(Handle<Image>, Vec2)> {
    let package = backgrounds.package()?;
    let name = sprite_per_id(id, ResourceKind::F24)?.name;
    let img = F24Image::parse(package.data_of(package.entry(name)?)).ok()?;
    let (l, a) = (img.width(), img.height());
    let mut rgba = img.to_rgba8(ChannelOrder::Rgb);
    for px in rgba.chunks_exact_mut(4) {
        px[3] = if px[0] < 8 && px[1] < 4 && px[2] < 8 {
            0
        } else {
            255
        };
    }
    let h = images.add(Image::new(
        Extent3d {
            width: l,
            height: a,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ));
    Some((h, Vec2::new(l as f32, a as f32)))
}

#[allow(clippy::too_many_arguments)]
pub fn draw_arrows_13(
    mut commands: Commands,
    frontend: Res<AppMenus>,
    time: Res<Time>,
    backgrounds: Option<Res<Backgrounds>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    root: Query<Entity, With<MenuRoot>>,
    mut images: ResMut<Assets<Image>>,
    mut pieces: Query<(&ArrowDo13, &mut Node, &mut Visibility, &mut ImageNode)>,
    mut state: Local<ArrowState>,
) {
    if pieces.is_empty() {
        if let Some(r) = root.iter().next() {
            for i in 0..6 {
                let e = commands
                    .spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            ..default()
                        },
                        ImageNode::default(),
                        Visibility::Hidden,
                        ArrowDo13(i),
                    ))
                    .id();
                commands.entity(r).add_children(&[e]);
            }
        }
        return;
    }
    let show = show_arrows(&frontend.0.menus);
    if show != state.visible {
        println!(
            "championship: yellow arrows {}",
            if show { "blinking" } else { "hidden" }
        );
        state.visible = show;
    }
    let imgs = match (&state.images, backgrounds.as_deref()) {
        (Some(i), _) => i.clone(),
        (None, Some(f)) if f.package().is_some() => {
            let esq = sprite_image(f, SPRITES.0, &mut images);
            let dir = sprite_image(f, SPRITES.1, &mut images);
            let i = esq.zip(dir).map(|((e, t), (d, _))| (e, d, t));
            println!(
                "championship: arrow ids 80/81 {}",
                if i.is_some() {
                    "loaded"
                } else {
                    "missing"
                }
            );
            state.images = Some(i.clone());
            i
        }
        _ => None,
    };
    let (Some((esq, dir, t)), true, Some(w)) = (imgs, show, window.iter().next()) else {
        for (_, _, mut vis, _) in pieces.iter_mut() {
            vis.set_if_neq(Visibility::Hidden);
        }
        return;
    };
    let f = state.advance_visible(time.delta_secs());
    let factor = menus_area(w)[1] / 480.0;
    for (arrow, mut node, mut vis, mut img) in pieces.iter_mut() {
        let (k, right) = (arrow.0 % 3, arrow.0 >= 3);
        let x = if right { XS[k].1 } else { XS[k].0 };
        let h = if right { &dir } else { &esq };
        if &img.image != h {
            img.image = h.clone();
        }
        img.color = Color::srgba(1.0, 1.0, 1.0, arrow_alpha(f[k]));
        node.left = Val::Px(x as f32 * factor);
        node.top = Val::Px(Y as f32 * factor);
        node.width = Val::Px(t.x * factor);
        node.height = Val::Px(t.y * factor);
        vis.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forces_rotate_each_second_tenth() {
        let (r, f) = advance(0.0, INITIAL_FORCES, 0.05);
        assert_eq!(f, INITIAL_FORCES);
        let (r, f) = advance(r, f, 0.06);
        assert_eq!(
            (r, f),
            (0.0, [0x9b, 0x37, 0xff]),
            "the strong one passes to the outer one"
        );
        let (_, f) = advance(0.0, [0x37, 0xff, 0x9b], 0.2);
        assert_eq!(f, INITIAL_FORCES, "3 steps and back to the start");
    }

    #[test]
    fn arrows_13_follow_active_career() {
        let mut m = Menus::default();
        m.campaign.region = 0;
        m.campaign.careers[1].emails.push(Default::default());
        m.go_to(frontend::CHAMPIONSHIP_SEASON);
        assert_eq!(m.block().selected, 0, "nothing unread in the active one: selection 0");
        m.mut_block().selected = 1;
        assert!(!show_arrows(&m));
        m.campaign.careers[0].emails.push(Default::default());
        m.go_to(frontend::CHAMPIONSHIP_SEASON);
        assert!(show_arrows(&m));
        m.campaign.region = 1;
        m.campaign.careers[0].emails[0].read = true;
        m.go_to(frontend::CHAMPIONSHIP_SEASON);
        assert!(show_arrows(&m), "now the active one is 1");
    }

    #[test]
    fn only_appear_in_13_with_emails_per_read_and_in_view_emails() {
        let mut m = Menus::default();
        m.go_to(frontend::CHAMPIONSHIP_SEASON);
        m.mut_block().selected = 1;
        assert!(!show_arrows(&m), "no e-mails, no arrows");
        m.campaign.emails.push(Default::default());
        assert!(
            !show_arrows(&m),
            "the count is from the entry, not from the frame"
        );
        m.go_to(frontend::CHAMPIONSHIP_SEASON);
        assert!(show_arrows(&m));
        m.mut_block().selected = 0;
        assert!(!show_arrows(&m), "on another item there are no arrows");
        m.mut_block().selected = 1;
        m.campaign.emails[0].read = true;
        assert!(
            show_arrows(&m),
            "read with 13 open: the count stays until the next entry"
        );
        m.go_to(frontend::CHAMPIONSHIP_SEASON);
        assert!(!show_arrows(&m), "all read");
    }

    #[test]
    fn arrow_alpha_is_force_over_256() {
        assert_eq!(arrow_alpha(0x80), 0.5);
        assert_eq!(arrow_alpha(0xff), 255.0 / 256.0);
        assert!(arrow_alpha(0xff) < 1.0);
    }

    #[test]
    fn forces_and_clock_persist_between_visits() {
        let mut e = ArrowState::default();
        assert_eq!(e.advance_visible(0.06), INITIAL_FORCES);
        assert_eq!(e.advance_visible(0.06), [0x9b, 0x37, 0xff]);
        assert_eq!(e.clock, 0.0);
        assert_eq!(e.advance_visible(0.05), [0x9b, 0x37, 0xff]);
        assert_eq!(e.clock, 0.05);
    }
}
