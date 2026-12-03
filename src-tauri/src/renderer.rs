use crate::audio::{Meter, SCOPE_LEN};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, WindowEvent, window::WindowBuilder};
use wgpu::util::DeviceExt;

const LABEL: &str = "gpu-scope";

const SHADER: &str = r#"
struct VertexOut { @builtin(position) pos: vec4f, @location(0) signal: f32 }
@vertex fn vertex(@location(0) point: vec2f, @location(1) signal: f32) -> VertexOut {
    var out: VertexOut;
    out.pos = vec4f(point, 0., 1.);
    out.signal = signal;
    return out;
}
@fragment fn fragment(in: VertexOut) -> @location(0) vec4f {
    return mix(vec4f(.035,.044,.05,1.), vec4f(1.,.46,.146,1.), in.signal);
}
"#;

pub fn open(
    app: AppHandle,
    meter: Arc<Mutex<crate::document::Document>>,
    title: String,
) -> Result<(), String> {
    if let Some(window) = app.get_window(LABEL) {
        return window.set_focus().map_err(|e| e.to_string());
    }
    let window = WindowBuilder::new(&app, LABEL)
        .title(title)
        .inner_size(720., 360.)
        .min_inner_size(300., 220.)
        .theme(Some(tauri::Theme::Dark))
        .build()
        .map_err(|e| e.to_string())?;
    let close = window.clone();
    app.run_on_main_thread(move || {
        let instance = wgpu::Instance::default();
        let surface = match instance.create_surface(window.clone()) {
            Ok(surface) => surface,
            Err(error) => {
                eprintln!("GPU scope: {error}");
                let _ = window.emit("renderer-error", error.to_string());
                let _ = window.close();
                return;
            }
        };
        let encode =
            |size: tauri::PhysicalSize<u32>| (u64::from(size.width) << 32) | u64::from(size.height);
        let size = Arc::new(AtomicU64::new(encode(
            window
                .inner_size()
                .unwrap_or(tauri::PhysicalSize::new(720, 360)),
        )));
        let stopped = Arc::new(AtomicBool::new(false));
        let window_stopped = stopped.clone();
        let window_size = size.clone();
        window.on_window_event(move |event| match event {
            WindowEvent::Resized(size) => window_size.store(encode(*size), Relaxed),
            WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed => {
                window_stopped.store(true, Relaxed)
            }
            _ => {}
        });
        thread::spawn(move || {
            let first = meter
                .lock()
                .map(|doc| doc.meter.clone())
                .unwrap_or_default();
            if let Err(error) =
                pollster::block_on(render(instance, surface, meter, first, size, stopped))
            {
                eprintln!("GPU scope: {error}");
                let _ = close.emit("renderer-error", error);
                let _ = close.close();
            }
        });
    })
    .map_err(|e| e.to_string())
}

async fn render(
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    document: Arc<Mutex<crate::document::Document>>,
    mut meter: Arc<Meter>,
    size: Arc<AtomicU64>,
    stopped: Arc<AtomicBool>,
) -> Result<(), String> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        })
        .await
        .map_err(|e| e.to_string())?;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default())
        .await
        .map_err(|e| e.to_string())?;
    let initial = size.load(Relaxed);
    let mut config = surface
        .get_default_config(
            &adapter,
            ((initial >> 32) as u32).max(1),
            (initial as u32).max(1),
        )
        .ok_or("No compatible surface format")?;
    config.present_mode = wgpu::PresentMode::Fifo;
    device.push_error_scope(wgpu::ErrorFilter::Validation);
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Scope grid and signal"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32];
    let layout = wgpu::VertexBufferLayout {
        array_stride: 12,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &attrs,
    };
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Scope lines"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[layout],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: config.format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::LineList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        multiview: None,
        cache: None,
    });
    if let Some(error) = device.pop_error_scope().await {
        return Err(error.to_string());
    }
    let mut grid = Vec::<[f32; 3]>::new();
    for step in 0..=10 {
        let x = -0.95 + step as f32 * 0.19;
        grid.extend([[x, -0.9, 0.], [x, 0.9, 0.]]);
    }
    for step in 0..=8 {
        let y = -0.9 + step as f32 * 0.225;
        let center = if step == 4 { 0.10 } else { 0. };
        grid.extend([[-0.95, y, center], [0.95, y, center]]);
    }
    let grid_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Scope grid"),
        contents: bytemuck::cast_slice(&grid),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let signal_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Scope signal"),
        size: ((SCOPE_LEN - 1) * 2 * 12) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::VERTEX,
        mapped_at_creation: false,
    });
    let mut configured = None;
    while !stopped.load(Relaxed) {
        let logical = size.load(Relaxed);
        let (width, height) = ((logical >> 32) as u32, logical as u32);
        if width == 0 || height == 0 {
            thread::sleep(Duration::from_millis(40));
            continue;
        }
        if configured != Some(logical) {
            config.width = width;
            config.height = height;
            surface.configure(&device, &config);
            configured = Some(logical);
        }
        if let Ok(doc) = document.try_lock() {
            meter = doc.meter.clone();
        }
        let audio = meter.scope();
        let mut vertices = [[0.; 3]; (SCOPE_LEN - 1) * 2];
        let point = |i: usize| {
            [
                -0.95 + i as f32 * 1.90 / (SCOPE_LEN - 1) as f32,
                (audio[i] * 2.8).clamp(-0.9, 0.9),
                1.,
            ]
        };
        for (i, segment) in vertices.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            segment[0] = point(i);
            segment[1] = point(i + 1);
        }
        queue.write_buffer(&signal_buffer, 0, bytemuck::cast_slice(&vertices));
        let texture = match surface.get_current_texture() {
            Ok(texture) => texture,
            Err(wgpu::SurfaceError::Outdated | wgpu::SurfaceError::Lost) => {
                configured = None;
                continue;
            }
            Err(wgpu::SurfaceError::Timeout | wgpu::SurfaceError::Other) => {
                thread::sleep(Duration::from_millis(25));
                continue;
            }
            Err(error) => return Err(error.to_string()),
        };
        let view = texture.texture.create_view(&Default::default());
        let mut commands = device.create_command_encoder(&Default::default());
        {
            let mut pass = commands.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.004,
                            g: 0.008,
                            b: 0.010,
                            a: 1.,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_vertex_buffer(0, grid_buffer.slice(..));
            pass.draw(0..grid.len() as u32, 0..1);
            pass.set_vertex_buffer(0, signal_buffer.slice(..));
            pass.draw(0..vertices.len() as u32, 0..1);
        }
        queue.submit([commands.finish()]);
        texture.present();
        thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn scope_shader_validates() {
        use wgpu::naga::{
            front::wgsl,
            valid::{Capabilities, ValidationFlags, Validator},
        };
        let shader = wgsl::parse_str(super::SHADER).expect("WGSL must parse");
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&shader)
            .expect("scope shader must validate");
    }
}
