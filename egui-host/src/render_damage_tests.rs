//! Нативный пиксельный oracle: production scissor/copy против полного кадра.
use super::*;
use crate::damage::DamageMemo;
use egui::{Color32, Rect, Stroke, pos2, vec2};
use egui_test_rig::Rig;

fn texture(device: &wgpu::Device, size: [u32; 2]) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("damage pixel oracle"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: WARM_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn pixels(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> Vec<u8> {
    let size = texture.size();
    let pitch = (size.width * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pixel oracle readback"),
        size: u64::from(pitch * size.height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pitch),
                rows_per_image: None,
            },
        },
        size,
    );
    queue.submit([encoder.finish()]);
    let (send, recv) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            send.send(result).unwrap()
        });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    recv.recv().unwrap().unwrap();
    let view = buffer.slice(..).get_mapped_range().unwrap();
    let result = view
        .chunks(pitch as usize)
        .flat_map(|row| row[..size.width as usize * 4].iter().copied())
        .collect();
    drop(view);
    buffer.unmap();
    result
}

fn paint(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut egui_wgpu::Renderer,
    target: &wgpu::Texture,
    jobs: &[egui::ClippedPrimitive],
    screen: &ScreenDescriptor,
    retained: Option<(&wgpu::Texture, &wgpu::Texture, [u32; 4])>,
    clear: Color32,
) {
    let mut encoder = device.create_command_encoder(&Default::default());
    let commands = renderer.update_buffers(device, queue, &mut encoder, jobs, screen);
    let view = target.create_view(&Default::default());
    let [r, g, b, a] = clear.to_normalized_gamma_f32();
    let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: r.into(),
                    g: g.into(),
                    b: b.into(),
                    a: a.into(),
                }),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    });
    renderer.render(&mut pass.forget_lifetime(), jobs, screen);
    if let Some((saved, output, region)) = retained {
        resolve_retained(&mut encoder, saved, target, output, region);
    }
    queue.submit(commands.into_iter().chain([encoder.finish()]));
}

#[test]
#[ignore = "нативный WARP и GPU readback; запускать отдельно на Windows"]
fn native_warp_damage_matches_full_pixels() {
    let instance = make_instance(false);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        force_fallback_adapter: true,
        ..Default::default()
    }))
    .expect("WARP adapter");
    assert_eq!(adapter.get_info().device_type, wgpu::DeviceType::Cpu);
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    let mut partial_count = 0;
    let mut full_vertices = 0usize;
    let mut partial_vertices = 0usize;
    for size in [[256, 160], [800, 500]] {
        for initial_p in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0] {
            let mut p = initial_p;
            let rig = Rig::new(vec2(size[0] as f32 / p, size[1] as f32 / p)).warmed_up();
            rig.ctx().set_pixels_per_point(p);
            let mut memo = DamageMemo::default();
            let saved = texture(&device, size);
            let scratch = texture(&device, size);
            let output = texture(&device, size);
            let reference = texture(&device, size);
            let mut renderer =
                egui_wgpu::Renderer::new(&device, WARM_FORMAT, RendererOptions::default());
            let mut last_atlas = None;
            for step in 0..24 {
                if step == 8 || step == 14 {
                    p = if step == 8 {
                        initial_p * 1.25
                    } else {
                        initial_p
                    };
                    rig.ctx().set_pixels_per_point(p);
                }
                if step == 16 {
                    memo.invalidate();
                }
                let clear = if step < 18 {
                    Color32::from_rgba_premultiplied(5, 10, 15, 30)
                } else {
                    Color32::BLACK
                };
                let frame = rig.frame(vec![], |ui| {
                    if step >= 20 {
                        let painter = ui.painter();
                        let galley = painter.layout_no_wrap(
                            "MMMM".into(),
                            egui::FontId::proportional(15.0),
                            Color32::WHITE,
                        );
                        let text =
                            egui::epaint::TextShape::new(pos2(40.0, 30.0), galley, Color32::WHITE)
                                .with_underline(Stroke::new(12.0, Color32::GREEN));
                        let bottom = text.visual_bounding_rect().bottom();
                        if step >= 22 {
                            painter.add(egui::epaint::Shape::Vec(vec![text.into()]));
                        } else {
                            painter.add(text);
                        }
                        // Damage касается только выступа толстого underline, вне mesh_bounds текста.
                        painter.rect_filled(
                            Rect::from_min_size(
                                pos2(48.0 + (step - 20) as f32 * 6.0, bottom + 4.0),
                                vec2(4.0, 2.0),
                            ),
                            0,
                            Color32::RED,
                        );
                        return;
                    }
                    egui::Grid::new("functions").striped(true).show(ui, |ui| {
                        for row in 0..12 {
                            ui.monospace(format!("{:08X}", 0x1400_1000_u32 + row * 16));
                            ui.label(format!("sub_{row:02}"));
                            let progress = if row == 3 { step as f32 / 24.0 } else { 0.5 };
                            ui.add(egui::ProgressBar::new(progress).desired_width(60.0));
                            ui.end_row();
                        }
                    });
                    let painter = ui.painter();
                    painter.rect_stroke(
                        Rect::from_min_size(
                            pos2(-10.0 + step as f32 * 0.3, -4.0),
                            vec2(40.0, 80.0),
                        ),
                        5,
                        Stroke::new(3.5, Color32::LIGHT_BLUE),
                        egui::StrokeKind::Outside,
                    );
                    let rotated = painter.layout_no_wrap(
                        "rotated glyphs".into(),
                        egui::FontId::proportional(12.0),
                        Color32::WHITE,
                    );
                    painter.add(
                        egui::epaint::TextShape::new(pos2(44.0, 72.0), rotated, Color32::WHITE)
                            .with_angle(0.35),
                    );
                    let origin = pos2(8.0, 8.0);
                    painter.rect_filled(
                        Rect::from_min_size(origin, vec2(80.0, 55.0)),
                        5,
                        Color32::DARK_BLUE,
                    );
                    let mut clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(140.0, 100.0));
                    if step == 12 {
                        clip.max.x = 50.0;
                    }
                    let painter = painter.with_clip_rect(clip);
                    painter.circle_filled(
                        pos2(28.0 + step as f32 * 0.7, 35.0),
                        12.0,
                        Color32::from_rgba_unmultiplied(255, 80, 30, 110),
                    );
                    painter.text(
                        pos2(7.0 + step as f32 * 0.4, 14.0),
                        egui::Align2::LEFT_TOP,
                        format!("Count {}", step % 10),
                        egui::FontId::proportional(15.0),
                        Color32::WHITE,
                    );
                    painter.line_segment(
                        [pos2(2.0, 3.0), pos2(60.0 + step as f32, 63.0)],
                        Stroke::new(1.5, Color32::GREEN),
                    );
                    if step != 10 {
                        painter.circle_filled(
                            pos2(48.0, 40.0),
                            10.0,
                            Color32::from_rgba_unmultiplied(0, 255, 100, 100),
                        );
                    }
                });
                let atlas = rig.ctx().fonts(|fonts| fonts.image());
                let textures = last_atlas.as_ref() != Some(&atlas);
                if textures {
                    renderer.update_texture(
                        &device,
                        &queue,
                        egui::TextureId::default(),
                        &egui::epaint::ImageDelta::full(
                            atlas.clone(),
                            egui::TextureOptions::LINEAR,
                        ),
                    );
                }
                last_atlas = Some(atlas);
                let key = FrameKey {
                    pixels_per_point: p,
                    size,
                    clear,
                    tessellation: rig.ctx().tessellation_options(|o| *o),
                };
                let region = memo.region(&frame.shapes, key, textures);
                if region != [0, 0, size[0], size[1]] {
                    partial_count += 1;
                }
                memo.record(&frame.shapes, key);
                let mut shapes = frame.shapes;
                let jobs = rig.ctx().tessellate(shapes.clone(), p);
                full_vertices += jobs
                    .iter()
                    .map(|job| match &job.primitive {
                        egui::epaint::Primitive::Mesh(mesh) => mesh.vertices.len(),
                        _ => 0,
                    })
                    .sum::<usize>();
                let screen = ScreenDescriptor {
                    size_in_pixels: size,
                    pixels_per_point: p,
                };
                paint(
                    &device,
                    &queue,
                    &mut renderer,
                    &reference,
                    &jobs,
                    &screen,
                    None,
                    clear,
                );
                if region != [0, 0, size[0], size[1]] {
                    restrict_shapes(&mut shapes, region, p);
                }
                let mut partial = rig.ctx().tessellate(shapes, p);
                partial_vertices += partial
                    .iter()
                    .map(|job| match &job.primitive {
                        egui::epaint::Primitive::Mesh(mesh) => mesh.vertices.len(),
                        _ => 0,
                    })
                    .sum::<usize>();
                restrict_jobs(&mut partial, region, p);
                paint(
                    &device,
                    &queue,
                    &mut renderer,
                    retained_target(&saved, &scratch, region),
                    &partial,
                    &screen,
                    Some((&saved, &output, region)),
                    clear,
                );
                let actual = pixels(&device, &queue, &output);
                let expected = pixels(&device, &queue, &reference);
                assert_eq!(
                    actual.iter().zip(&expected).filter(|(a, b)| a != b).count(),
                    0,
                    "size={size:?} dpi={p} step={step} region={region:?}"
                );
            }
        }
    }
    assert!(
        partial_count >= 40,
        "oracle обязан реально проверить частичные кадры: {partial_count}"
    );
    assert!(
        partial_vertices < full_vertices,
        "coarse culling обязан уменьшить геометрию: {partial_vertices}/{full_vertices}"
    );
    println!("vertices: full={full_vertices}, damage={partial_vertices}");
    println!(
        "384 frames: exact pixel parity, {partial_count} partial frames, two sizes, DPI 1/1.25/1.5/1.75/2/2.5/3/4 with live scale changes and a striped function grid"
    );
}
