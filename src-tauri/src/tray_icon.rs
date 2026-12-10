use tauri::image::Image;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayVisualState {
    Ready,
    Muted,
    EngineDisconnected,
    PermissionOrError,
}

/// タスクトレイ用の状態別アイコン (32x32 RGBA) を純 Rust でレンダリングする
pub fn create_tray_icon(state: TrayVisualState) -> Image<'static> {
    const SIZE: usize = 32;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];

    let bg = match state {
        TrayVisualState::Ready => [0x16u8, 0xA3, 0x4A, 0xFF],              // Green
        TrayVisualState::Muted => [0x64u8, 0x74, 0x8B, 0xFF],              // Slate
        TrayVisualState::EngineDisconnected => [0xD9u8, 0x77, 0x06, 0xFF], // Amber
        TrayVisualState::PermissionOrError => [0xDCu8, 0x26, 0x26, 0xFF],  // Red
    };

    // 角丸四角 (x=1..31, y=1..31, r=7) をアンチエイリアス描画
    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let cov = rounded_rect_coverage(fx, fy, 1.0, 1.0, 30.0, 30.0, 7.0);
            if cov > 0.0 {
                blend_pixel(&mut rgba, SIZE, x, y, [bg[0], bg[1], bg[2], (255.0 * cov) as u8]);
            }
        }
    }

    let white = [255u8, 255, 255, 255];

    // スピーカー本体: 台形 (x=7..18, y=7..25)
    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let in_rect = (7.0..=12.0).contains(&fx) && (12.0..=20.0).contains(&fy);
            let in_cone = if (12.0..=18.0).contains(&fx) {
                let t = (fx - 12.0) / 6.0;
                let half_h = 4.0 + 5.0 * t; // 12..20 -> 7..25
                (fy - 16.0).abs() <= half_h
            } else {
                false
            };
            if in_rect || in_cone {
                blend_pixel(&mut rgba, SIZE, x, y, white);
            }
        }
    }

    // 右側インジケータ (状態別: 音波 / × / !)
    match state {
        TrayVisualState::Muted => {
            draw_thick_line(&mut rgba, SIZE, (21.0, 12.0), (27.0, 20.0), 1.25, white);
            draw_thick_line(&mut rgba, SIZE, (27.0, 12.0), (21.0, 20.0), 1.25, white);
        }
        TrayVisualState::EngineDisconnected | TrayVisualState::PermissionOrError => {
            draw_thick_line(&mut rgba, SIZE, (24.0, 9.0), (24.0, 17.0), 1.25, white);
            draw_circle(&mut rgba, SIZE, (24.0, 22.0), 1.7, white);
        }
        TrayVisualState::Ready => {
            draw_arc(&mut rgba, SIZE, (18.5, 16.0), 4.6, (-0.75, 0.75), 1.15, white);
            draw_arc(&mut rgba, SIZE, (18.5, 16.0), 8.0, (-0.78, 0.78), 1.15, white);
        }
    }

    Image::new_owned(rgba, SIZE as u32, SIZE as u32)
}

fn rounded_rect_coverage(px: f32, py: f32, rx: f32, ry: f32, rw: f32, rh: f32, radius: f32) -> f32 {
    let cx = rx + rw * 0.5;
    let cy = ry + rh * 0.5;
    let hx = rw * 0.5 - radius;
    let hy = rh * 0.5 - radius;
    let dx = (px - cx).abs() - hx;
    let dy = (py - cy).abs() - hy;
    let dist = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - radius;
    (0.5 - dist).clamp(0.0, 1.0)
}

fn draw_thick_line(
    rgba: &mut [u8],
    size: usize,
    p0: (f32, f32),
    p1: (f32, f32),
    radius: f32,
    color: [u8; 4],
) {
    let vx = p1.0 - p0.0;
    let vy = p1.1 - p0.1;
    let len_sq = vx * vx + vy * vy;
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let t = if len_sq > 0.0 {
                (((px - p0.0) * vx + (py - p0.1) * vy) / len_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let proj_x = p0.0 + t * vx;
            let proj_y = p0.1 + t * vy;
            let dist = ((px - proj_x).powi(2) + (py - proj_y).powi(2)).sqrt();
            let cov = (radius + 0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_pixel(rgba, size, x, y, [color[0], color[1], color[2], (color[3] as f32 * cov) as u8]);
            }
        }
    }
}

fn draw_circle(rgba: &mut [u8], size: usize, center: (f32, f32), radius: f32, color: [u8; 4]) {
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let dist = ((px - center.0).powi(2) + (py - center.1).powi(2)).sqrt();
            let cov = (radius + 0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_pixel(rgba, size, x, y, [color[0], color[1], color[2], (color[3] as f32 * cov) as u8]);
            }
        }
    }
}

fn draw_arc(
    rgba: &mut [u8],
    size: usize,
    center: (f32, f32),
    radius: f32,
    angle_range: (f32, f32),
    half_thickness: f32,
    color: [u8; 4],
) {
    let (angle_min, angle_max) = angle_range;
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5 - center.0;
            let py = y as f32 + 0.5 - center.1;
            let angle = py.atan2(px);
            if angle < angle_min || angle > angle_max {
                continue;
            }
            let r = (px * px + py * py).sqrt();
            let dist = (r - radius).abs();
            let cov = (half_thickness + 0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_pixel(rgba, size, x, y, [color[0], color[1], color[2], (color[3] as f32 * cov) as u8]);
            }
        }
    }
}

fn blend_pixel(rgba: &mut [u8], size: usize, x: usize, y: usize, src: [u8; 4]) {
    let idx = (y * size + x) * 4;
    let sa = src[3] as f32 / 255.0;
    let da = rgba[idx + 3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        return;
    }
    for c in 0..3 {
        let sc = src[c] as f32 / 255.0;
        let dc = rgba[idx + c] as f32 / 255.0;
        let out_c = (sc * sa + dc * da * (1.0 - sa)) / out_a;
        rgba[idx + c] = (out_c * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    rgba[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
}
