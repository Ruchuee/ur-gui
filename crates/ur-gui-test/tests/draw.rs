//! A golden image for every drawing primitive.
//!
//! Each scene is drawn at several pixel densities. The references are in `tests/golden`.

use std::path::Path;

use ur_gui_test::{Image, Scene, SoftwareRenderer, Tolerance, assert_golden};

#[track_caller]
fn golden(name: &str) {
    let scene = Scene::ALL
        .iter()
        .find(|scene| scene.name == name)
        .expect("no such scene");
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (suffix, density) in Scene::DENSITIES {
        let (requests, data) = scene.build(density);
        let mut renderer = SoftwareRenderer::new();
        for request in &requests {
            renderer.apply(request);
        }
        let [width, height] = data.target_size();
        let mut image = Image::new(width, height, Scene::BACKGROUND);
        renderer.render(&data, &mut image);
        let name = format!("{name}@{suffix}");
        assert_golden(&directory, &name, &image, Tolerance::SAME_RENDERER);
    }
}

macro_rules! golden_tests {
    ($($name:ident)*) => {
        $(
            #[test]
            fn $name() {
                golden(stringify!($name));
            }
        )*

        #[test]
        fn every_scene_has_a_test() {
            let tests = [$(stringify!($name)),*];
            for scene in Scene::ALL {
                assert!(tests.contains(&scene.name), "{}", scene.name);
            }
        }
    };
}

golden_tests! {
    line
    line_positions
    line_h_v
    polyline
    rect
    rect_rounded
    rect_corners
    rect_filled
    quad_triangle
    circle
    ngon
    ellipse
    bezier
    polygon
    path
    image
    mesh
    clip_rect
    channels
    flags
    gradient_transform
    gradients
    shadows
    text
    text_hinting
    text_layout
    text_colors
    text_large
    text_styles
    text_scripts
    text_options
    text_lcd
    text_lcd_colors
    text_lcd_layout
    text_smoothing
    text_in_color
}
