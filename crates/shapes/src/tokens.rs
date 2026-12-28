//! Quantitative design tokens shared across shapes, compositor, and shell views.
//! Grounded on a 4px spacing grid and Apple HIG / Emil Kowalski interaction rules.

// Spacing (4px base grid)
pub const SPACE_1: f32 = 4.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_5: f32 = 20.0;
pub const EDGE_MARGIN: f32 = 10.0;
pub const ISLAND_GAP: f32 = 8.0;

// Surface & control heights (DIPs)
pub const BAR_H: f32 = 44.0;
pub const DOCK_H: f32 = 48.0;
pub const PILL_H: f32 = 46.0;
pub const PILL_TOAST_H: f32 = 62.0;
pub const DOCK_SLOT: f32 = 44.0;
pub const CONTROL_SM: f32 = 28.0;
pub const CONTROL_MD: f32 = 32.0;
pub const CONTROL_LG: f32 = 34.0;

// Closed corner radius scale (DIPs)
pub const RADIUS_XS: f32 = 8.0;
pub const RADIUS_SM: f32 = 11.0;
pub const RADIUS_MD: f32 = 15.0;
pub const RADIUS_LG: f32 = 18.0;
pub const RADIUS_MENU: f32 = RADIUS_LG;
pub const RADIUS_XL: f32 = 24.0;
pub const RADIUS_PANEL: f32 = 28.0;

// Glass rim thickness & elevation offsets (DIPs)
pub const RIM_CLASSIC: f32 = 1.0;
pub const RIM_LIQUID: f32 = 1.25;
pub const RIM_PRISM: f32 = 1.6;
pub const RIM_BRUTALIST: f32 = 2.0;
pub const BRUTALIST_SHADOW_OFFSET: f32 = 4.0;

// Motion & interaction craft
/// Strong ease-out curve (`cubic-bezier(0.23, 1, 0.32, 1)`).
pub const EASE_OUT: (f32, f32, f32, f32) = (0.23, 1.0, 0.32, 1.0);
/// Subtle tactile press scale for glass islands (`0.95..=0.98`).
pub const PRESS_GLASS: f32 = 0.97;
/// Responsive press scale for dock app icons.
pub const PRESS_ICON: f32 = 0.92;
/// Popover enter/exit scales (never animate from near-zero).
pub const POP_ENTER_SCALE: f32 = 0.94;
pub const POP_EXIT_SCALE: f32 = 0.96;
/// Dock sprite enter/exit scales (subtle pop, never `scale(0)`).
pub const SPRITE_ENTER_SCALE: f32 = 0.86;
pub const SPRITE_EXIT_SCALE: f32 = 0.88;
/// Asymmetric exit speed relative to enter duration (exits faster than enters).
pub const POP_EXIT_FACTOR: f32 = 0.65;
/// Dock magnification peak factor and horizontal influence radius (DIPs).
pub const DOCK_MAGNIFY: f32 = 1.48;
pub const DOCK_REACH: f32 = 112.0;
