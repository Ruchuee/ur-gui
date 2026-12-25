//! How drawing is divided into commands and buffers.

use std::sync::Arc;

use ur_gui::Ui;
use ur_gui::draw::{DrawBuffers, DrawCallback, DrawData, DrawList, DrawShared, Painter, Shadow};
use ur_gui::math::{Color, Rect, Vec2};
use ur_gui::texture::TextureId;
use ur_gui_test::Harness;

const IMAGE: TextureId = TextureId::User(1);

/// Draws a list and checks what every renderer relies on.
fn draw(scene: impl FnOnce(&mut Painter<'_>)) -> Option<DrawBuffers> {
    let mut shared = DrawShared::new();
    let mut list = DrawList::new(&shared, 1.0);
    scene(&mut Painter::new(&mut list, &mut shared));
    let mut data = DrawData::default();
    data.begin([0.0, 0.0], [100.0, 100.0], 1.0);
    data.add_list(&mut list);
    assert!(list.is_empty());

    let list = data.lists().first()?.clone();
    let mut next = 0;
    for cmd in &list.commands {
        assert_eq!(cmd.first_index, next);
        assert!(cmd.index_count > 0 || cmd.callback.is_some());
        next += cmd.index_count;
        for &index in &list.indices[cmd.first_index as usize..next as usize] {
            assert!((cmd.base_vertex as usize + usize::from(index)) < list.vertices.len());
        }
    }
    assert_eq!(next as usize, list.indices.len());
    Some(list)
}

fn rect(p: &mut Painter<'_>, x: f32) {
    p.rect(Rect::from_min_size([x, 0.0], [5.0, 5.0]))
        .fill(Color::WHITE);
}

#[test]
fn an_unused_list_is_dropped() {
    assert!(draw(|_| {}).is_none());
    // Neither does an empty clip scope or an invisible shape leave a trace.
    let list = draw(|p| {
        p.with_clip_rect(([0.0, 0.0], [9.0, 9.0]), |_| {});
        p.circle([5.0, 5.0], 3.0).fill(Color::TRANSPARENT);
        p.line([0.0, 0.0], [9.0, 0.0]).stroke(Color::WHITE, 0.0);
    });
    assert!(list.is_none());
}

#[test]
fn shapes_share_a_command() {
    let list = draw(|p| {
        rect(p, 0.0);
        p.circle([50.0, 50.0], 10.0).fill(Color::WHITE);
        p.line([0.0, 0.0], [50.0, 50.0]).stroke(Color::WHITE, 2.0);
        // Not worth a command either: nothing is drawn with that clip rectangle.
        p.with_clip_rect(([0.0, 0.0], [9.0, 9.0]), |_| {});
        p.rect(([0.0, 0.0], [50.0, 50.0]))
            .rounding(4.0)
            .stroke(Color::WHITE, 1.0);
    });
    assert_eq!(list.unwrap().commands.len(), 1);
}

#[test]
fn clip_rects_and_textures_start_commands() {
    let clip = Rect::new([0.0, 0.0], [20.0, 20.0]);
    let list = draw(|p| {
        rect(p, 0.0);
        p.with_clip_rect(clip, |p| rect(p, 10.0));
        rect(p, 20.0);
        p.image(IMAGE, ([0.0, 0.0], [9.0, 9.0])).draw();
        p.image(IMAGE, ([10.0, 0.0], [19.0, 9.0])).draw();
    })
    .unwrap();
    assert_eq!(list.commands.len(), 4);
    assert_eq!(list.commands[1].clip_rect, clip);
    assert_eq!(list.commands[2].clip_rect, list.commands[0].clip_rect);
    assert_eq!(list.commands[3].texture, IMAGE);
    assert_eq!(list.commands[3].index_count, 12);
}

#[test]
fn callbacks_keep_their_place() {
    let list = draw(|p| {
        p.callback(DrawCallback::Custom(Arc::new(7_u32)));
        rect(p, 0.0);
        p.callback(DrawCallback::ResetRenderState);
        rect(p, 10.0);
        p.new_draw_call();
        rect(p, 20.0);
    })
    .unwrap();
    let kinds: Vec<_> = list
        .commands
        .iter()
        .map(|cmd| match &cmd.callback {
            Some(DrawCallback::Custom(value)) => {
                assert_eq!(value.downcast_ref::<u32>(), Some(&7));
                "custom"
            }
            Some(DrawCallback::ResetRenderState) => "reset",
            None => "draw",
        })
        .collect();
    assert_eq!(kinds, ["custom", "draw", "reset", "draw", "draw"]);
}

#[test]
fn channels_merge_in_order() {
    let clip = Rect::new([0.0, 0.0], [20.0, 20.0]);
    let list = draw(|p| {
        rect(p, 1.0);
        p.with_channels(3, |channels| {
            // Alternating would take a command each time without channels.
            for i in 0..3 {
                let x = i as f32 * 10.0;
                channels
                    .channel(2)
                    .with_clip_rect(clip, |p| rect(p, 200.0 + x));
                rect(channels.channel(0), 2.0 + x);
                // Channels can be nested.
                channels.channel(1).with_channels(2, |channels| {
                    rect(channels.channel(1), 101.0 + x);
                    rect(channels.channel(0), 100.0 + x);
                });
            }
        });
        rect(p, 300.0);
    })
    .unwrap();
    assert_eq!(list.commands.len(), 3);
    assert_eq!(list.commands[1].clip_rect, clip);
    let order: Vec<f32> = list
        .indices
        .chunks(6)
        .map(|quad| list.vertices[usize::from(quad[0])].pos.x)
        .collect();
    assert_eq!(
        order,
        [
            1.0, 2.0, 12.0, 22.0, 100.0, 101.0, 110.0, 111.0, 120.0, 121.0, 200.0, 210.0, 220.0,
            300.0
        ]
    );
}

#[test]
fn large_lists_continue_with_a_new_base_vertex() {
    const RECTS: usize = 40_000;
    let list = draw(|p| {
        for i in 0..RECTS {
            rect(p, i as f32);
        }
    })
    .unwrap();
    assert_eq!(list.vertices.len(), RECTS * 4);
    assert_eq!(list.commands.len(), 3);
    for cmd in &list.commands {
        for i in (cmd.first_index..cmd.first_index + cmd.index_count).step_by(6) {
            let vertex = cmd.base_vertex as usize + usize::from(list.indices[i as usize]);
            assert_eq!(list.vertices[vertex].pos.x, (i / 6) as f32);
        }
    }
}

#[test]
fn long_lines_continue_in_another_command() {
    const POINTS: usize = 100_000;
    let points: Vec<Vec2> = (0..POINTS)
        .map(|i| Vec2::new(i as f32, (i % 2) as f32))
        .collect();
    for closed in [false, true] {
        let list = draw(|p| {
            // Not at the start of a command.
            rect(p, 0.0);
            let line = p.polyline(&points);
            let mut line = if closed { line.closed() } else { line };
            line.stroke(Color::WHITE, 1.0);
        })
        .unwrap();
        assert_eq!(list.commands.len(), 4);
        // No triangle reaches further than its segment, except where the line closes.
        let mut wide = 0;
        for cmd in &list.commands {
            let range = cmd.first_index as usize..(cmd.first_index + cmd.index_count) as usize;
            for triangle in list.indices[range].chunks(3) {
                let x = |i: usize| {
                    list.vertices[cmd.base_vertex as usize + usize::from(triangle[i])]
                        .pos
                        .x
                };
                let min = x(0).min(x(1)).min(x(2));
                let max = x(0).max(x(1)).max(x(2));
                wide += usize::from(max - min > 6.0);
            }
        }
        assert_eq!(wide, if closed { 2 } else { 0 });
        assert_eq!(list.indices.len(), 6 + (POINTS - usize::from(!closed)) * 6);
    }
}

#[test]
fn degenerate_shapes_stay_finite() {
    let same = [Vec2::new(5.0, 5.0); 4];
    let line = [
        Vec2::ZERO,
        Vec2::new(9.0, 0.0),
        Vec2::new(4.0, 0.0),
        Vec2::new(9.0, 0.0),
    ];
    let list = draw(|p| {
        for points in [&same[..], &same[..1], &[], &line] {
            for thickness in [0.0, 0.5, 1.0, 1000.0] {
                p.polyline(points).stroke(Color::WHITE, thickness);
                p.polyline(points).closed().stroke(Color::WHITE, thickness);
            }
            p.convex_polygon(points).fill(Color::WHITE);
            p.concave_polygon(points).fill(Color::WHITE);
        }
        p.line(same[0], same[0])
            .square_caps()
            .stroke(Color::WHITE, 3.0);
        for size in [-5.0, 0.0, 0.01, 1.0] {
            let rect = Rect::from_min_size([0.0, 0.0], [size, 10.0]);
            p.rect(rect).rounding(3.0).fill(Color::WHITE);
            p.rect(rect).rounding(3.0).stroke(Color::WHITE, 2.0);
            p.circle([5.0, 5.0], size).fill(Color::WHITE);
            p.circle([5.0, 5.0], size).stroke(Color::WHITE, 2.0);
            p.ngon([5.0, 5.0], size, 5).stroke(Color::WHITE, 2.0);
            p.ellipse([5.0, 5.0], [size, 3.0]).fill(Color::WHITE);
            p.ellipse([5.0, 5.0], [size, 3.0]).stroke(Color::WHITE, 2.0);
        }
        p.ngon([5.0, 5.0], 5.0, 2).fill(Color::WHITE);
        p.path().stroke(Color::WHITE, 1.0);
    })
    .unwrap();
    for vertex in &list.vertices {
        assert!(
            vertex.pos.x.is_finite() && vertex.pos.y.is_finite(),
            "{vertex:?}"
        );
    }
}

#[test]
fn buffers_are_reused_between_frames() {
    let mut shared = DrawShared::new();
    let mut lists = [DrawList::new(&shared, 1.0), DrawList::new(&shared, 1.0)];
    let mut data = DrawData::default();
    let mut frame = || {
        data.begin([0.0, 0.0], [100.0, 100.0], 1.0);
        for (list, count) in lists.iter_mut().zip([10, 1000]) {
            list.reset(&shared, 1.0);
            for i in 0..count {
                rect(&mut Painter::new(list, &mut shared), i as f32);
            }
            data.add_list(list);
        }
        data.lists()
            .iter()
            .map(|list| (list.vertices.as_ptr(), list.vertices.capacity()))
            .collect::<Vec<_>>()
    };
    // Two sets of buffers alternate.
    let frames: Vec<_> = (0..6).map(|_| frame()).collect();
    assert_ne!(frames[2], frames[3]);
    assert_eq!(frames[2], frames[4]);
    assert_eq!(frames[3], frames[5]);
    assert!(frames[2][0].1 < frames[2][1].1);
}

#[test]
fn repeated_shadows_between_pixels_look_like_new_ones() {
    let shadow = |ui: &mut Ui, (at, size): (Vec2, Vec2)| {
        let rect = Rect::from_min_size(at, size);
        let shadow = Shadow::new(Color::BLACK, 3.0).offset([0.0, 1.0]);
        let mut p = ui.background_draw_list();
        p.rect(rect).rounding(7.0).shadow(shadow);
    };
    let vertices = |ui: &Harness| {
        let lists = ui.ctx.output().draw_data.lists();
        let vertices = lists.iter().flat_map(|list| list.vertices.iter().copied());
        vertices.collect::<Vec<_>>()
    };
    // On pixels and between them, in one direction and in both.
    // The last one has the same hole as the first at a density of 1, but is not the same.
    let rects = [
        ([10.0, 20.0], [28.0, 14.0]),
        ([10.4, 20.0], [28.0, 14.0]),
        ([33.3, 41.7], [28.0, 14.0]),
        ([10.0, 20.0], [28.0, 14.0]),
        ([10.5, 20.5], [29.0, 15.0]),
    ];
    for scale in [1.0, 1.25, 1.5] {
        let mut used = Harness::new([800.0, 600.0], scale);
        for rect in rects.map(|(at, size)| (Vec2::from(at), Vec2::from(size))) {
            // Drawn, kept, and then repeated.
            for _ in 0..3 {
                used.frame(|ui| shadow(ui, rect));
            }
            let mut new = Harness::new([800.0, 600.0], scale);
            new.frame(|ui| shadow(ui, rect));
            let (used, new) = (vertices(&used), vertices(&new));
            assert_eq!(used.len(), new.len());
            for (a, b) in used.iter().zip(&new) {
                let distance = (a.pos - b.pos).length().max((a.uv - b.uv).length());
                assert!(distance < 1e-3, "{rect:?} at {scale}: {a:?} {b:?}");
                assert_eq!(a.color, b.color);
            }
        }
    }
}
