//! Real GPU-refracting Apple Liquid Glass compositor backed by `rune_light::GlassRenderer`.
//!
//! Partitions Rune's per-frame paint instances into:
//! 1. Base UI (ambient backdrop, sidebars, workspace card, SQL editor, results grid)
//! 2. Workspace-level Liquid Glass slabs (floating toolbar capsule, SQL completion popover)
//!    refracting the base UI, followed by their crisp foreground glyphs/controls
//! 3. Modal scrim + modal Liquid Glass sheets (`Connections`, `Transaction active`)
//!    refracting the workspace + scrim, followed by their crisp foreground UI
//! 4. Single linear-HDR (`Rgba16Float`) to 8-bit TPDF-dithered resolve pass.
//!
//! Stays at 0 frames/sec at rest (`animating() == false`).

use rune::compose::{Compositor, DeviceKey, Frame};
use rune::render::{Instance, KIND_LAYER, KIND_LAYER_END};
use rune_light::{Glass, GlassLight, GlassRenderer, GlassSettings};

use crate::PgnativeApp;

/// Mark for the floating workspace toolbar capsule (`workspace-header-capsule`).
pub const GLASS_TOOLBAR_MARK: u32 = 1;
/// Mark for the floating SQL completion popover (`completion-popup`).
pub const GLASS_POPOVER_MARK: u32 = 2;
/// Mark for modal backdrop scrims rendered underneath modal glass sheets.
pub const MODAL_SCRIM_MARK: u32 = 3;
/// Mark for floating modal Liquid Glass sheets (`connections-modal-card`, `tx-disconnect-dialog`)
/// and any dropdown menus layered above them.
pub const GLASS_MODAL_MARK: u32 = 4;

const HDR: rune_gpu::TextureFormat = rune_gpu::TextureFormat::Rgba16Float;

const RESOLVE_WGSL: &str = r"
@group(0) @binding(0) var src: texture_2d<f32>;

struct V { @builtin(position) pos: vec4f }

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> V {
    let p = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u));
    var o: V;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    return o;
}

fn pcg(v: u32) -> u32 {
    let s = v * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

fn u01(n: u32) -> f32 {
    return f32(pcg(n) >> 8u) * (1.0 / 16777216.0);
}

fn to_srgb(c: vec3f) -> vec3f {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3f(0.0)), vec3f(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3f(0.0031308));
}

fn from_srgb(c: vec3f) -> vec3f {
    let lo = c / 12.92;
    let hi = pow((max(c, vec3f(0.0)) + 0.055) / 1.055, vec3f(2.4));
    return select(hi, lo, c <= vec3f(0.04045));
}

fn dithered(pos: vec2f) -> vec3f {
    let ip = vec2u(pos);
    let c = textureLoad(src, vec2i(ip), 0);
    let n = u01(ip.x + pcg(ip.y)) + u01(ip.x * 7919u + pcg(ip.y + 104729u)) - 1.0;
    return clamp(to_srgb(clamp(c.rgb, vec3f(0.0), vec3f(1.0))) + vec3f(n / 255.0), vec3f(0.0), vec3f(1.0));
}

@fragment
fn fs_resolve_srgb(in: V) -> @location(0) vec4f {
    return vec4f(from_srgb(dithered(in.pos.xy)), 1.0);
}

@fragment
fn fs_resolve_unorm(in: V) -> @location(0) vec4f {
    return vec4f(dithered(in.pos.xy), 1.0);
}
";

struct Tex {
    _tex: rune_gpu::Texture,
    view: rune_gpu::TextureView,
}

fn create_hdr_tex(
    device: &rune_gpu::Device,
    label: &str,
    size: (u32, u32),
    usage: rune_gpu::TextureUsages,
) -> Tex {
    let tex = device.create_texture(&rune_gpu::TextureDescriptor {
        label: Some(label),
        size: rune_gpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: rune_gpu::TextureDimension::D2,
        format: HDR,
        usage,
        view_formats: &[],
    });
    let view = tex.create_view(&rune_gpu::TextureViewDescriptor::default());
    Tex { _tex: tex, view }
}

struct GpuRes {
    device_key: DeviceKey,
    size: (u32, u32),
    format: rune_gpu::TextureFormat,
    scene_a: Tex,
    scene_b: Tex,
    black: Tex,
    glass: GlassRenderer,
    resolve_pipeline: rune_gpu::RenderPipeline,
    resolve_bg_a: rune_gpu::BindGroup,
    resolve_bg_b: rune_gpu::BindGroup,
}

impl GpuRes {
    fn new(
        device: &rune_gpu::Device,
        queue: &rune_gpu::Queue,
        device_key: DeviceKey,
        size: (u32, u32),
        format: rune_gpu::TextureFormat,
        ui: &mut rune::render::Renderer,
    ) -> Self {
        use rune_gpu::TextureUsages as U;
        ui.add_format(device, HDR);
        let rt = U::RENDER_ATTACHMENT | U::TEXTURE_BINDING;
        let scene_a = create_hdr_tex(device, "pgnative glass scene a", size, rt);
        let scene_b = create_hdr_tex(device, "pgnative glass scene b", size, rt);

        // 1x1 black HDR fluence texture (zeroed via COPY_DST upload once on init).
        let black_tex = device.create_texture(&rune_gpu::TextureDescriptor {
            label: Some("pgnative glass black fluence"),
            size: rune_gpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: rune_gpu::TextureDimension::D2,
            format: HDR,
            usage: U::TEXTURE_BINDING | U::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            rune_gpu::TexelCopyTextureInfo {
                texture: &black_tex,
                mip_level: 0,
                origin: rune_gpu::Origin3d::ZERO,
                aspect: rune_gpu::TextureAspect::All,
            },
            &[0u8; 8],
            rune_gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8),
                rows_per_image: Some(1),
            },
            rune_gpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let black_view = black_tex.create_view(&rune_gpu::TextureViewDescriptor::default());
        let black = Tex {
            _tex: black_tex,
            view: black_view,
        };

        let glass = GlassRenderer::new(device, size.0.max(1), size.1.max(1), HDR);

        let module = device.create_shader_module(rune_gpu::ShaderModuleDescriptor {
            label: Some("pgnative glass resolve"),
            source: rune_gpu::ShaderSource::Wgsl(RESOLVE_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&rune_gpu::BindGroupLayoutDescriptor {
            label: Some("pgnative glass resolve bgl"),
            entries: &[rune_gpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: rune_gpu::ShaderStages::FRAGMENT,
                ty: rune_gpu::BindingType::Texture {
                    sample_type: rune_gpu::TextureSampleType::Float { filterable: false },
                    view_dimension: rune_gpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&rune_gpu::PipelineLayoutDescriptor {
            label: Some("pgnative glass resolve pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let entry = if format.is_srgb() {
            "fs_resolve_srgb"
        } else {
            "fs_resolve_unorm"
        };
        let resolve_pipeline = device.create_render_pipeline(&rune_gpu::RenderPipelineDescriptor {
            label: Some("pgnative glass resolve"),
            layout: Some(&layout),
            vertex: rune_gpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: rune_gpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: rune_gpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: rune_gpu::MultisampleState::default(),
            fragment: Some(rune_gpu::FragmentState {
                module: &module,
                entry_point: Some(entry),
                compilation_options: rune_gpu::PipelineCompilationOptions::default(),
                targets: &[Some(rune_gpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: rune_gpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let make_bg = |view: &rune_gpu::TextureView| {
            device.create_bind_group(&rune_gpu::BindGroupDescriptor {
                label: None,
                layout: &bgl,
                entries: &[rune_gpu::BindGroupEntry {
                    binding: 0,
                    resource: rune_gpu::BindingResource::TextureView(view),
                }],
            })
        };
        let resolve_bg_a = make_bg(&scene_a.view);
        let resolve_bg_b = make_bg(&scene_b.view);

        Self {
            device_key,
            size,
            format,
            scene_a,
            scene_b,
            black,
            glass,
            resolve_pipeline,
            resolve_bg_a,
            resolve_bg_b,
        }
    }
}

fn begin_pass<'e>(
    enc: &'e mut rune_gpu::CommandEncoder,
    view: &'e rune_gpu::TextureView,
    clear: Option<[f32; 4]>,
) -> rune_gpu::RenderPass<'e> {
    let load = clear.map_or(rune_gpu::LoadOp::Load, |c| {
        rune_gpu::LoadOp::Clear(rune_gpu::Color {
            r: f64::from(c[0]),
            g: f64::from(c[1]),
            b: f64::from(c[2]),
            a: f64::from(c[3]),
        })
    });
    enc.begin_render_pass(&rune_gpu::RenderPassDescriptor {
        label: Some("pgnative liquid glass"),
        color_attachments: &[Some(rune_gpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: rune_gpu::Operations {
                load,
                store: rune_gpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

fn apply_opacity(ins: &Instance, opacity: f32) -> Instance {
    let mut out = *ins;
    out.scale_opacity(opacity);
    out
}

/// Real GPU-refracting Apple Liquid Glass compositor for pgNative.
#[derive(Default)]
pub struct LiquidGlassCompositor {
    res: Option<GpuRes>,
}

impl LiquidGlassCompositor {
    fn collect_workspace_slabs(
        rt: &rune::Runtime<PgnativeApp>,
        s: f32,
        is_dark: bool,
    ) -> Vec<Glass> {
        let mut slabs = Vec::with_capacity(2);
        let tint = if is_dark {
            [0.0006, 0.00045, 0.0003]
        } else {
            [0.00025, 0.0002, 0.00015]
        };

        if let Some((r, opacity)) = rt
            .presented("workspace-header-capsule")
            .filter(|(r, a)| r[2] > 1.0 && r[3] > 1.0 && *a > 0.01)
        {
            let radius = (r[3] * 0.5) * s;
            slabs.push(
                Glass::rounded(r[0] * s, r[1] * s, r[2] * s, r[3] * s, radius)
                    .thickness(26.0 * s)
                    .bevel(18.0 * s)
                    .dome(3.5 * s)
                    .gap(8.0 * s)
                    .ior(1.5)
                    .dispersion(0.022)
                    .frost(0.28)
                    .presence(opacity)
                    .tint(tint),
            );
        }

        if let Some((r, opacity)) = rt
            .presented("completion-popup")
            .filter(|(r, a)| r[2] > 1.0 && r[3] > 1.0 && *a > 0.01)
        {
            slabs.push(
                Glass::rounded(r[0] * s, r[1] * s, r[2] * s, r[3] * s, -14.0 * s)
                    .thickness(24.0 * s)
                    .bevel(16.0 * s)
                    .dome(2.5 * s)
                    .gap(8.0 * s)
                    .ior(1.5)
                    .dispersion(0.018)
                    .frost(0.35)
                    .presence(opacity)
                    .tint(tint),
            );
        }

        slabs
    }

    fn collect_modal_slabs(rt: &rune::Runtime<PgnativeApp>, s: f32, is_dark: bool) -> Vec<Glass> {
        let mut slabs = Vec::with_capacity(2);
        let tint = if is_dark {
            [0.0005, 0.00038, 0.00025]
        } else {
            [0.0002, 0.00016, 0.00012]
        };

        for key in ["connections-modal-card", "tx-disconnect-dialog"] {
            if let Some((r, opacity)) = rt
                .presented(key)
                .filter(|(r, a)| r[2] > 1.0 && r[3] > 1.0 && *a > 0.01)
            {
                slabs.push(
                    Glass::rounded(r[0] * s, r[1] * s, r[2] * s, r[3] * s, -24.0 * s)
                        .thickness(38.0 * s)
                        .bevel(26.0 * s)
                        .dome(4.0 * s)
                        .gap(14.0 * s)
                        .ior(1.5)
                        .dispersion(0.020)
                        .frost(0.42)
                        .presence(opacity)
                        .tint(tint),
                );
            }
        }

        slabs
    }

    fn studio_light(w: f32, s: f32, is_dark: bool) -> GlassLight {
        let color = if is_dark {
            [0.95, 0.98, 1.05, 0.0]
        } else {
            [1.0, 1.0, 1.0, 0.0]
        };
        GlassLight {
            pos: [w * 0.35, -180.0 * s, 480.0 * s, 300.0 * s],
            color,
        }
    }

    fn settings(s: f32, is_dark: bool, is_modal: bool) -> GlassSettings {
        if is_modal {
            GlassSettings {
                env: if is_dark { 0.55 } else { 0.72 },
                shadow: if is_dark { 0.58 } else { 0.24 },
                shadow_offset: [0.0, 18.0 * s],
                shadow_blur: 32.0 * s,
                caustic: if is_dark { 0.45 } else { 0.35 },
            }
        } else {
            GlassSettings {
                env: if is_dark { 0.48 } else { 0.68 },
                shadow: if is_dark { 0.42 } else { 0.16 },
                shadow_offset: [0.0, 10.0 * s],
                shadow_blur: 20.0 * s,
                caustic: if is_dark { 0.40 } else { 0.30 },
            }
        }
    }
}

impl Compositor<PgnativeApp> for LiquidGlassCompositor {
    fn animating(&self) -> bool {
        false
    }

    fn release_gpu(&mut self) {
        self.res = None;
    }

    #[allow(clippy::cast_precision_loss)]
    fn render(&mut self, f: &mut Frame<'_, PgnativeApp>) {
        let device_key = f.device_key();
        if self
            .res
            .as_ref()
            .is_none_or(|r| r.device_key != device_key || r.size != f.size || r.format != f.format)
        {
            self.res = None;
            self.res = Some(GpuRes::new(
                f.device, f.queue, device_key, f.size, f.format, f.ui,
            ));
        }

        let res = self.res.as_mut().expect("gpu resources initialized");
        let rt = &mut *f.rt;
        let scale = rt.env().scale;
        let is_dark = rt.state.theme_override.unwrap_or(rt.env().system_dark);
        let clear = rt.clear_color();
        let w = f.size.0 as f32;

        let workspace_slabs = Self::collect_workspace_slabs(rt, scale, is_dark);
        let modal_slabs = Self::collect_modal_slabs(rt, scale, is_dark);

        // Partition Rune's instances into base backdrop, workspace glass foreground,
        // modal scrim, and modal glass foreground.
        let paint = rt.paint_buffers_mut();
        let inst = paint.instances;
        let marks = paint.marks;

        let mut base_ui: Vec<Instance> = Vec::with_capacity(inst.len());
        let mut ws_glass_fg: Vec<Instance> = Vec::new();
        let mut modal_scrim: Vec<Instance> = Vec::new();
        let mut modal_glass_fg: Vec<Instance> = Vec::new();

        let mut opacity = 1.0_f32;
        let mut opacity_stack: Vec<f32> = Vec::new();
        for (i, ins) in inst.iter().enumerate() {
            if (ins.params[1] - KIND_LAYER).abs() < 0.5 {
                opacity_stack.push(opacity);
                let layer_opacity = if ins.fill[3].is_finite() {
                    ins.fill[3].clamp(0.0, 1.0)
                } else {
                    1.0
                };
                opacity *= layer_opacity;
                continue;
            }
            if (ins.params[1] - KIND_LAYER_END).abs() < 0.5 {
                opacity = opacity_stack.pop().unwrap_or(1.0);
                continue;
            }

            let flattened = apply_opacity(ins, opacity);
            let mark = marks.get(i).copied().unwrap_or(0);
            match mark {
                GLASS_TOOLBAR_MARK | GLASS_POPOVER_MARK => ws_glass_fg.push(flattened),
                MODAL_SCRIM_MARK => modal_scrim.push(flattened),
                GLASS_MODAL_MARK => modal_glass_fg.push(flattened),
                _ => base_ui.push(flattened),
            }
        }

        let ranges = f.ui.prepare_lists(
            f.device,
            f.queue,
            paint.atlas,
            &[&base_ui, &ws_glass_fg, &modal_scrim, &modal_glass_fg],
            f.size,
        );

        let enc = &mut *f.encoder;
        let light = Self::studio_light(w, scale, is_dark);
        let lights = [light];

        // Pass 1: Draw base UI into scene_a (HDR linear).
        {
            let mut p = begin_pass(enc, &res.scene_a.view, Some(clear));
            f.ui.draw_range(&mut p, HDR, ranges[0].clone());
        }

        // Track which ping-pong buffer holds the current composed scene (`true` = scene_a, `false` = scene_b).
        let mut current_is_a = true;

        // Pass 2: Workspace Liquid Glass slabs (toolbar capsule + completion popover)
        if !workspace_slabs.is_empty() {
            let settings = Self::settings(scale, is_dark, false);
            res.glass.render(
                f.device,
                f.queue,
                enc,
                &workspace_slabs,
                &lights,
                settings,
                &res.scene_a.view,
                &res.black.view,
                &res.scene_b.view,
            );
            current_is_a = false;
        }
        if !ws_glass_fg.is_empty() {
            let target_view = if current_is_a {
                &res.scene_a.view
            } else {
                &res.scene_b.view
            };
            let mut p = begin_pass(enc, target_view, None);
            f.ui.draw_range(&mut p, HDR, ranges[1].clone());
        }

        // Pass 3: Modal scrim + Modal Liquid Glass sheets (Connections / TX Active)
        if !modal_scrim.is_empty() {
            let target_view = if current_is_a {
                &res.scene_a.view
            } else {
                &res.scene_b.view
            };
            let mut p = begin_pass(enc, target_view, None);
            f.ui.draw_range(&mut p, HDR, ranges[2].clone());
        }
        if !modal_slabs.is_empty() {
            let settings = Self::settings(scale, is_dark, true);
            if current_is_a {
                res.glass.render(
                    f.device,
                    f.queue,
                    enc,
                    &modal_slabs,
                    &lights,
                    settings,
                    &res.scene_a.view,
                    &res.black.view,
                    &res.scene_b.view,
                );
                current_is_a = false;
            } else {
                res.glass.render(
                    f.device,
                    f.queue,
                    enc,
                    &modal_slabs,
                    &lights,
                    settings,
                    &res.scene_b.view,
                    &res.black.view,
                    &res.scene_a.view,
                );
                current_is_a = true;
            }
        }
        if !modal_glass_fg.is_empty() {
            let target_view = if current_is_a {
                &res.scene_a.view
            } else {
                &res.scene_b.view
            };
            let mut p = begin_pass(enc, target_view, None);
            f.ui.draw_range(&mut p, HDR, ranges[3].clone());
        }

        // Pass 4: Single linear-HDR -> 8-bit TPDF-dithered resolve to swapchain / headless target.
        let resolve_bg = if current_is_a {
            &res.resolve_bg_a
        } else {
            &res.resolve_bg_b
        };
        {
            let mut p = begin_pass(enc, f.target, Some([0.0, 0.0, 0.0, 1.0]));
            p.set_pipeline(&res.resolve_pipeline);
            p.set_bind_group(0, resolve_bg, &[]);
            p.draw(0..3, 0..1);
        }
    }
}
