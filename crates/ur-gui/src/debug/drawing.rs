//! What was drawn in the last frame, down to each triangle.
//!
//! Ported from `DebugNodeDrawList` and `DebugNodeDrawCmdShowMeshAndBoundingBox` in `imgui.cpp`.

use super::{HIGHLIGHT, shown_rect};
use crate::draw::{DrawBuffers, DrawCmd, DrawFlags, ListOwner};
use crate::math::{Color, Rect, Vec2};
use crate::viewport::ViewportId;
use crate::{HoveredFlags, TreeNode, Ui};

/// The corners of a triangle of a command.
fn triangle(list: &DrawBuffers, command: &DrawCmd, index: usize) -> Option<[usize; 3]> {
    let first = command.first_index as usize + index * 3;
    let indices = list.indices.get(first..first + 3)?;
    let base = command.base_vertex as usize;
    Some([0, 1, 2].map(|i| base + usize::from(indices[i])))
}

fn corners(list: &DrawBuffers, vertices: [usize; 3]) -> Option<[Vec2; 3]> {
    let at = |i: usize| list.vertices.get(vertices[i]).map(|vertex| vertex.pos);
    Some([at(0)?, at(1)?, at(2)?])
}

fn area([a, b, c]: [Vec2; 3]) -> f32 {
    let (u, v) = (b - a, c - a);
    (u.x * v.y - u.y * v.x).abs() * 0.5
}

impl Ui {
    pub(super) fn debug_drawing(&mut self) {
        let mut view = std::mem::take(&mut self.debug.view);
        self.checkbox(
            "Triangles of the command under the mouse",
            &mut view.shows_mesh,
        );
        let mut shows_bounds = !view.hides_bounds;
        self.checkbox("Its clip rectangle and bounds", &mut shows_bounds);
        view.hides_bounds = !shows_bounds;
        let (mesh, bounds) = (view.shows_mesh, shows_bounds);
        self.debug.view = view;

        let drawing = self.last_drawing();
        for (viewport, data) in &drawing {
            if self.viewports.get(*viewport).is_none() {
                continue;
            }
            self.with_id(viewport, |ui| {
                ui.separator_text(&format!("{viewport:?}"));
                for (i, list) in data.lists().iter().enumerate() {
                    let text = format!(
                        "{}: {} vertices, {} triangles, {} commands",
                        ui.owner_name(list.owner),
                        list.vertices.len(),
                        list.indices.len() / 3,
                        list.commands.len()
                    );
                    ui.with_id(i, |ui| {
                        TreeNode::new("list").text(&text).show(ui, |ui| {
                            ui.debug_list(*viewport, list, mesh, bounds);
                        });
                    });
                }
            });
        }
        self.debug.snapshot.drawing = drawing;
    }

    fn owner_name(&self, owner: ListOwner) -> String {
        match owner {
            ListOwner::Window(id) => match self.windows.find(id) {
                Some(idx) => format!("{:?}", self.windows[idx].name),
                None => "A window".into(),
            },
            ListOwner::Background => "Behind all windows".into(),
            ListOwner::Foreground => "In front of all windows".into(),
            ListOwner::Dim => "Behind a modal window".into(),
            ListOwner::Unknown => "Unknown".into(),
        }
    }

    fn debug_list(&mut self, viewport: ViewportId, list: &DrawBuffers, mesh: bool, bounds: bool) {
        for (i, command) in list.commands.iter().enumerate() {
            let count = command.index_count as usize / 3;
            if command.callback.is_some() {
                self.bullet_text("Something that the renderer calls");
                continue;
            }
            let text = format!(
                "{count} triangles, {:?}, clipped at {}",
                command.texture,
                shown_rect(command.clip_rect)
            );
            self.with_id(i, |ui| {
                let shown = TreeNode::new("command").text(&text).show(ui, |ui| {
                    let all = (0..count).filter_map(|i| triangle(list, command, i));
                    let covered: f32 = all
                        .filter_map(|vertices| corners(list, vertices))
                        .map(area)
                        .sum();
                    ui.text_fmt(format_args!(
                        "From index {} and vertex {}, covers about {covered:.0} units",
                        command.first_index, command.base_vertex
                    ));
                    let mut clipper = ui.clipper(count);
                    while let Some(range) = clipper.step(ui) {
                        for i in range {
                            ui.debug_triangle(viewport, list, command, i);
                        }
                    }
                });
                // While it is open, this is about its content.
                if shown.is_none() || ui.item_hovered(HoveredFlags::empty()) {
                    let is_hovered = ui.item_hovered(HoveredFlags::empty());
                    if is_hovered && (mesh || bounds) {
                        ui.mark_command(viewport, list, command, mesh, bounds);
                    }
                }
            });
        }
    }

    fn debug_triangle(
        &mut self,
        viewport: ViewportId,
        list: &DrawBuffers,
        command: &DrawCmd,
        index: usize,
    ) {
        let Some(vertices) = triangle(list, command, index) else {
            self.text_disabled("Outside of the buffers");
            return;
        };
        let mut text = format!("{index}:");
        for i in vertices {
            if let Some(vertex) = list.vertices.get(i) {
                text += &format!(
                    "  ({:.1}, {:.1}) #{:08X}",
                    vertex.pos.x,
                    vertex.pos.y,
                    u32::from_be_bytes(vertex.color)
                );
            }
        }
        self.with_id(index, |ui| {
            ui.selectable(&format!("{text}##triangle"), false)
        });
        if self.item_hovered(HoveredFlags::empty())
            && let Some(corners) = corners(list, vertices)
        {
            self.foreground_of(viewport)
                .polyline(&corners)
                .closed()
                .stroke(HIGHLIGHT, 1.0);
        }
    }

    fn mark_command(
        &mut self,
        viewport: ViewportId,
        list: &DrawBuffers,
        command: &DrawCmd,
        mesh: bool,
        bounds: bool,
    ) {
        let count = command.index_count as usize / 3;
        let triangles = (0..count).filter_map(|i| corners(list, triangle(list, command, i)?));
        let triangles: Vec<_> = triangles.collect();
        let points = triangles.iter().flatten();
        let around = points.fold(None, |around: Option<Rect>, &point| {
            let point = Rect::new(point, point);
            Some(around.map_or(point, |around| around.union(point)))
        });
        let mut p = self.foreground_of(viewport);
        if mesh {
            // Thin triangles can be read better without smoothing.
            p.with_flags(DrawFlags::ANTI_ALIASED_LINES, false, |p| {
                for corners in &triangles {
                    p.polyline(corners).closed().stroke(HIGHLIGHT, 1.0);
                }
            });
        }
        if bounds {
            p.rect(command.clip_rect)
                .stroke(Color::rgb(1.0, 0.0, 1.0), 1.0);
            if let Some(around) = around {
                p.rect(around).stroke(Color::rgb(0.0, 1.0, 1.0), 1.0);
            }
        }
    }
}
