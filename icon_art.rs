// Desenho do ícone, usado pelo build do app e do instalador (via include!).

/// Desenha o logo em `size` pixels, com 4×4 amostras por pixel para bordas suaves.
fn draw_logo(size: u32) -> RgbaImage {
    let ss = 4u32;
    let mut img = RgbaImage::new(size, size);
    let s = size as f32;
    let radius = s * 0.24;
    let pts: [(f32, f32); 6] = [(-0.36, 0.03), (-0.16, 0.03), (-0.06, -0.26), (0.07, 0.29), (0.16, 0.03), (0.36, 0.03)];
    let pts: Vec<(f32, f32)> = pts.iter().map(|(x, y)| (s / 2.0 + x * s, s / 2.0 + y * s)).collect();
    let half_w = (s * 0.045).max(0.9);
    let blue = [74.0f32, 140.0, 245.0];
    let blue2 = [52.0f32, 110.0, 230.0];
    for py in 0..size {
        for px in 0..size {
            let mut acc = [0.0f32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let x = px as f32 + (sx as f32 + 0.5) / ss as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / ss as f32;
                    // quadrado arredondado
                    let qx = (x - s / 2.0).abs() - (s / 2.0 - radius);
                    let qy = (y - s / 2.0).abs() - (s / 2.0 - radius);
                    let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
                    if d > 0.0 {
                        continue;
                    }
                    // degradê vertical
                    let t = y / s;
                    let mut c = [
                        blue[0] * (1.0 - t) + blue2[0] * t,
                        blue[1] * (1.0 - t) + blue2[1] * t,
                        blue[2] * (1.0 - t) + blue2[2] * t,
                    ];
                    // linha de pulso
                    let mut dist = f32::MAX;
                    for w in pts.windows(2) {
                        let (ax, ay) = w[0];
                        let (bx, by) = w[1];
                        let (vx, vy) = (bx - ax, by - ay);
                        let h = (((x - ax) * vx + (y - ay) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
                        let (dx, dy) = (x - ax - vx * h, y - ay - vy * h);
                        dist = dist.min((dx * dx + dy * dy).sqrt());
                    }
                    if dist <= half_w {
                        c = [255.0, 255.0, 255.0];
                    }
                    acc[0] += c[0];
                    acc[1] += c[1];
                    acc[2] += c[2];
                    acc[3] += 255.0;
                }
            }
            let n = (ss * ss) as f32;
            let a = acc[3] / n;
            if a > 0.0 {
                let k = acc[3] / 255.0;
                img.put_pixel(px, py, Rgba([(acc[0] / k) as u8, (acc[1] / k) as u8, (acc[2] / k) as u8, a as u8]));
            }
        }
    }
    img
}

