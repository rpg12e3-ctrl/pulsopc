//! Tema e componentes visuais, com o modo Cyber (neon + glitch).
//!
//! Efeitos do modo Cyber:
//! - aberração cromática (texto em três camadas: magenta, ciano e branco, levemente deslocadas);
//! - rajadas de glitch: a cada poucos segundos, por ~0,2 s, faixas horizontais deslocadas e coloridas;
//! - scanlines de monitor CRT, uma faixa de varredura descendo devagar e vinheta nas bordas;
//! - brilho neon (contornos repetidos com transparência crescente);
//! - grade em perspectiva (synthwave) no fundo, rolando devagar;
//! - painéis de HUD com cantos cortados e colchetes nas pontas;
//! - leve tremulação (flicker) dos detalhes neon.

use crate::egui::{self, Color32, CornerRadius, FontFamily, FontId, Margin, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, Ui, Vec2};

pub fn hsl(h: f32, s: f32, l: f32) -> Color32 {
    let s = s / 100.0;
    let l = l / 100.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h % 360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    Color32::from_rgb(((r + m) * 255.0) as u8, ((g + m) * 255.0) as u8, ((b + m) * 255.0) as u8)
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Mistura duas cores (0 = a, 1 = b).
pub fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Luminância relativa (WCAG 2.x) de uma cor opaca.
pub fn luminance(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// Razão de contraste WCAG entre duas cores opacas (1 a 21).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Contorno de foco do teclado (Tab) para widgets desenhados à mão.
pub fn focus_ring(ui: &Ui, t: &Theme, resp: &Response, radius: CornerRadius) {
    if resp.has_focus() {
        ui.painter().rect_stroke(resp.rect.expand(2.0), radius, Stroke::new(2.0f32, t.primary), egui::StrokeKind::Outside);
    }
}

/// A mesma cor (opaca) com outra transparência.
pub fn with_a(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// Estilos disponíveis.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Cyber,
    Dark,
    Light,
}

impl Style {
    pub fn key(&self) -> &'static str {
        match self {
            Style::Cyber => "cyber",
            Style::Dark => "dark",
            Style::Light => "light",
        }
    }
    pub fn from_key(k: &str) -> Style {
        match k {
            "dark" => Style::Dark,
            "light" => Style::Light,
            _ => Style::Cyber,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub bg: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub surface_active: Color32,
    pub input: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub primary: Color32,
    pub primary_subtle: Color32,
    pub on_primary: Color32,
    /// Segunda cor de destaque (magenta no Cyber).
    pub accent2: Color32,
    pub success: Color32,
    pub success_subtle: Color32,
    pub warning: Color32,
    pub warning_subtle: Color32,
    pub danger: Color32,
    pub danger_subtle: Color32,
    pub dark: bool,
    pub style: Style,
    /// Efeitos animados (glitch, scanlines, grade).
    pub fx: bool,
}

impl Theme {
    pub fn from_style(style: Style, fx: bool) -> Theme {
        let mut t = match style {
            Style::Cyber => Theme::cyber(),
            Style::Dark => Theme::dark(),
            Style::Light => Theme::light(),
        };
        t.fx = fx && style == Style::Cyber;
        t
    }

    pub fn cyber() -> Theme {
        Theme {
            bg: Color32::from_rgb(6, 5, 14),
            sidebar: rgba(9, 8, 20, 250),
            surface: rgba(13, 13, 28, 242),
            surface_hover: rgba(22, 22, 44, 235),
            surface_active: Color32::from_rgb(30, 29, 58),
            input: Color32::from_rgb(9, 9, 22),
            border: rgba(0, 240, 255, 55),
            text: Color32::from_rgb(226, 240, 255),
            text2: Color32::from_rgb(150, 170, 202),
            text3: Color32::from_rgb(124, 136, 172),
            primary: Color32::from_rgb(0, 240, 255),
            primary_subtle: rgba(0, 240, 255, 30),
            on_primary: Color32::from_rgb(4, 6, 16),
            accent2: Color32::from_rgb(255, 42, 109),
            success: Color32::from_rgb(0, 255, 159),
            success_subtle: rgba(0, 255, 159, 26),
            warning: Color32::from_rgb(249, 240, 2),
            warning_subtle: rgba(249, 240, 2, 24),
            danger: Color32::from_rgb(255, 42, 109),
            danger_subtle: rgba(255, 42, 109, 30),
            dark: true,
            style: Style::Cyber,
            fx: true,
        }
    }

    pub fn dark() -> Theme {
        Theme {
            bg: hsl(210.0, 11.0, 7.0),
            sidebar: hsl(220.0, 11.0, 11.0),
            surface: hsl(218.0, 11.0, 15.0),
            surface_hover: hsl(218.0, 12.0, 18.0),
            surface_active: hsl(219.0, 13.0, 22.0),
            input: hsl(218.0, 13.0, 12.0),
            border: hsl(217.0, 11.0, 20.0),
            text: hsl(216.0, 24.0, 96.0),
            text2: hsl(218.0, 11.0, 73.0),
            text3: hsl(218.0, 8.0, 60.0),
            primary: hsl(217.0, 90.0, 64.0),
            primary_subtle: hsl(215.0, 50.0, 23.0),
            // texto escuro: branco sobre este azul fica abaixo de 4,5:1
            on_primary: Color32::from_rgb(4, 6, 16),
            accent2: hsl(258.0, 78.0, 68.0),
            success: hsl(146.0, 58.0, 50.0),
            success_subtle: hsl(152.0, 44.0, 16.0),
            warning: hsl(39.0, 87.0, 62.0),
            warning_subtle: hsl(36.0, 41.0, 19.0),
            danger: hsl(356.0, 83.0, 70.0),
            danger_subtle: hsl(349.0, 30.0, 21.0),
            dark: true,
            style: Style::Dark,
            fx: false,
        }
    }

    pub fn light() -> Theme {
        Theme {
            bg: hsl(216.0, 29.0, 97.0),
            sidebar: Color32::WHITE,
            surface: Color32::WHITE,
            surface_hover: hsl(216.0, 45.0, 98.0),
            surface_active: hsl(219.0, 70.0, 96.0),
            input: Color32::WHITE,
            border: hsl(217.0, 20.0, 91.0),
            text: hsl(220.0, 21.0, 11.0),
            text2: hsl(219.0, 13.0, 40.0),
            text3: hsl(217.0, 10.0, 44.0),
            primary: hsl(217.0, 85.0, 47.0),
            primary_subtle: hsl(218.0, 100.0, 95.0),
            on_primary: Color32::WHITE,
            accent2: hsl(258.0, 78.0, 58.0),
            success: hsl(146.0, 60.0, 30.0),
            success_subtle: hsl(142.0, 58.0, 94.0),
            warning: hsl(32.0, 90.0, 32.0),
            warning_subtle: hsl(41.0, 100.0, 93.0),
            danger: hsl(356.0, 75.0, 44.0),
            danger_subtle: hsl(355.0, 100.0, 96.0),
            dark: false,
            style: Style::Light,
            fx: false,
        }
    }

    /// Troca as cores de destaque pelas escolhidas pela pessoa (Configurações > Cores).
    pub fn with_colors(mut self, primary: Option<[u8; 3]>, accent2: Option<[u8; 3]>) -> Theme {
        if let Some([r, g, b]) = primary {
            self.primary = Color32::from_rgb(r, g, b);
            if self.cyber_mode() {
                self.primary_subtle = with_a(self.primary, 30);
                self.border = with_a(self.primary, 55);
            } else {
                let base = if self.dark { self.bg } else { Color32::WHITE };
                self.primary_subtle = mix(base, self.primary, if self.dark { 0.25 } else { 0.12 });
            }
            // texto escuro ou branco: o que der mais contraste (WCAG) sobre a cor escolhida
            let navy = Color32::from_rgb(4, 6, 16);
            self.on_primary = if contrast(navy, self.primary) >= contrast(Color32::WHITE, self.primary) { navy } else { Color32::WHITE };
        }
        if let Some([r, g, b]) = accent2 {
            self.accent2 = Color32::from_rgb(r, g, b);
        }
        self
    }

    pub fn cyber_mode(&self) -> bool {
        self.style == Style::Cyber
    }

    /// Raio dos cantos: quase reto no Cyber, arredondado nos outros.
    pub fn r(&self, n: u8) -> CornerRadius {
        if self.cyber_mode() {
            CornerRadius::same(2)
        } else {
            CornerRadius::same(n)
        }
    }

    /// Família de fonte para números e rótulos técnicos.
    pub fn num_family(&self) -> FontFamily {
        if self.cyber_mode() {
            FontFamily::Monospace
        } else {
            FontFamily::Proportional
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = self.bg;
        v.window_fill = if self.cyber_mode() { Color32::from_rgb(12, 12, 26) } else { self.surface };
        v.extreme_bg_color = self.input;
        v.faint_bg_color = self.surface_hover;
        // Sem override_text_color: ele venceria a cor do texto selecionado (abas, filtros).
        // A cor padrão do texto vem do fg_stroke de cada estado.
        v.override_text_color = None;
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.fg_stroke.color = self.text;
        }
        v.window_stroke = Stroke::new(1.0f32, if self.cyber_mode() { self.primary.gamma_multiply(0.6) } else { self.border });
        v.window_corner_radius = self.r(14);
        v.selection.bg_fill = if self.cyber_mode() { self.primary.gamma_multiply(0.45) } else { self.primary };
        v.hyperlink_color = self.primary;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = self.r(8);
        }
        v.widgets.inactive.bg_fill = self.surface_hover;
        v.widgets.inactive.weak_bg_fill = self.surface_hover;
        v.widgets.inactive.bg_stroke = Stroke::new(
            1.0f32,
            match self.style {
                Style::Cyber => with_a(self.primary, 80),
                Style::Dark => hsl(218.0, 10.0, 32.0),
                Style::Light => hsl(216.0, 21.0, 78.0),
            },
        );
        v.widgets.hovered.bg_fill = self.surface_active;
        v.widgets.hovered.weak_bg_fill = self.surface_active;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0f32, self.primary);
        // Pressionado ou com foco do teclado: fundo neutro e contorno primário grosso, para o
        // foco aparecer sem trocar a cor do texto.
        v.widgets.active.bg_fill = self.surface_active;
        v.widgets.active.weak_bg_fill = self.surface_active;
        v.widgets.active.bg_stroke = Stroke::new(2.0f32, self.primary);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0f32, self.border);
        // Texto selecionado (abas, filtros, perfil): no Cyber o fundo é ciano escurecido e o texto
        // fica claro (ciano sobre ele dá só 4,3:1); nos outros o fundo é o primário cheio e o texto usa on_primary.
        v.selection.stroke = Stroke::new(1.0f32, if self.cyber_mode() { self.text } else { self.on_primary });

        ctx.set_visuals(v);
        ctx.style_mut(|s| {
            s.spacing.item_spacing = Vec2::new(8.0, 8.0);
            s.spacing.button_padding = Vec2::new(12.0, 6.0);
            // Campos de texto, caixas e abas com a mesma altura dos botões.
            s.spacing.interact_size.y = 28.0;
            s.spacing.text_edit_width = 260.0;
            s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.0));
            s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.0));
            s.text_styles.insert(egui::TextStyle::Heading, FontId::proportional(24.0));
            s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.0));
        });
    }

    pub fn band_color(&self, score: u32) -> Color32 {
        if score >= 80 {
            self.success
        } else if score >= 55 {
            self.warning
        } else {
            self.danger
        }
    }
}

// ------------------------------------------------------------------ efeitos

/// Número pseudoaleatório 0..1 a partir de uma semente (estável dentro do mesmo quadro).
pub fn rnd(seed: u64) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    (x % 10_000) as f32 / 10_000.0
}

/// Intensidade do glitch agora (0 = calmo, 1 = rajada). Rajadas de ~0,22 s a cada 3–7 s.
pub fn glitch_level(ctx: &egui::Context, t: &Theme) -> f32 {
    if !t.fx {
        return 0.0;
    }
    // Um glitch por janela de 5 s, em posição sorteada dentro dela: custo fixo,
    // não cresce com o tempo de uso.
    const SLOT: f64 = 5.0;
    let time = ctx.input(|i| i.time);
    let k = (time / SLOT).floor();
    let start = k * SLOT + rnd(k as u64 * 31 + 7) as f64 * (SLOT - 1.0);
    let into = time - start;
    if into < 0.0 {
        return 0.0;
    }
    let dur = 0.22;
    if into < dur {
        (1.0 - (into / dur) as f32).max(0.25)
    } else {
        0.0
    }
}

fn time_seed(ctx: &egui::Context) -> u64 {
    (ctx.input(|i| i.time) * 30.0) as u64
}

/// Fundo: grade em perspectiva rolando devagar e um brilho no horizonte.
pub fn paint_background(ctx: &egui::Context, t: &Theme) {
    let rect = ctx.screen_rect();
    let p = ctx.layer_painter(egui::LayerId::background());
    p.rect_filled(rect, CornerRadius::ZERO, t.bg);
    if !t.cyber_mode() {
        return;
    }
    let time = ctx.input(|i| i.time) as f32;
    let horizon = rect.top() + rect.height() * 0.70;
    // brilho do horizonte
    for i in 0..10 {
        let h = 6.0 + i as f32 * 9.0;
        let a = (12.0 - i as f32 * 1.2).max(0.0) as u8;
        p.rect_filled(
            Rect::from_min_max(Pos2::new(rect.left(), horizon - h), Pos2::new(rect.right(), horizon + 2.0)),
            CornerRadius::ZERO,
            with_a(t.accent2, a / 6),
        );
    }
    let cx = rect.center().x;
    let grid = with_a(t.accent2, 34);
    let grid2 = with_a(t.primary, 22);
    // linhas que convergem para o ponto de fuga
    let n = 26;
    for i in -n..=n {
        let xb = cx + i as f32 * rect.width() / 12.0;
        p.line_segment([Pos2::new(cx + i as f32 * 14.0, horizon), Pos2::new(xb, rect.bottom())], Stroke::new(1.0f32, grid));
    }
    // linhas horizontais, mais espaçadas perto de quem olha, rolando
    let speed = if t.fx { 0.18 } else { 0.0 };
    let off = (time * speed).fract();
    for j in 0..18 {
        let z = (j as f32 + off) / 18.0;
        let y = horizon + (rect.bottom() - horizon) * z * z;
        p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(1.0f32, if j % 3 == 0 { grid2 } else { grid }));
    }
    p.line_segment([Pos2::new(rect.left(), horizon), Pos2::new(rect.right(), horizon)], Stroke::new(1.5f32, with_a(t.accent2, 60)));
}

/// Camada por cima de tudo: scanlines, faixa de varredura, vinheta e rajadas de glitch.
pub fn paint_overlay(ctx: &egui::Context, t: &Theme) {
    if !t.cyber_mode() {
        return;
    }
    let rect = ctx.screen_rect();
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("cyber_overlay")));
    // scanlines
    let mut y = rect.top();
    while y < rect.bottom() {
        p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(1.0f32, rgba(0, 0, 0, 34)));
        y += 3.0;
    }
    // vinheta: bordas escurecidas
    let mut mesh = egui::Mesh::default();
    let dark = rgba(0, 0, 0, 120);
    let clear = Color32::TRANSPARENT;
    let edge = 90.0;
    let bands = [
        (Rect::from_min_max(rect.left_top(), Pos2::new(rect.right(), rect.top() + edge)), [dark, dark, clear, clear]),
        (Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - edge), rect.right_bottom()), [clear, clear, dark, dark]),
        (Rect::from_min_max(rect.left_top(), Pos2::new(rect.left() + edge, rect.bottom())), [dark, clear, clear, dark]),
        (Rect::from_min_max(Pos2::new(rect.right() - edge, rect.top()), rect.right_bottom()), [clear, dark, dark, clear]),
    ];
    for (r, c) in bands {
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(r.left_top(), c[0]);
        mesh.colored_vertex(r.right_top(), c[1]);
        mesh.colored_vertex(r.right_bottom(), c[2]);
        mesh.colored_vertex(r.left_bottom(), c[3]);
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    p.add(Shape::mesh(mesh));
    if !t.fx {
        return;
    }
    // faixa de varredura descendo
    let time = ctx.input(|i| i.time) as f32;
    let sy = rect.top() + ((time / 7.0).fract() * (rect.height() + 200.0)) - 100.0;
    for i in 0..12 {
        let a = (12 - i) as u8;
        p.rect_filled(
            Rect::from_min_max(Pos2::new(rect.left(), sy - i as f32 * 6.0), Pos2::new(rect.right(), sy - i as f32 * 6.0 + 6.0)),
            CornerRadius::ZERO,
            with_a(t.primary, a),
        );
    }
    // rajada de glitch
    let g = glitch_level(ctx, t);
    if g > 0.0 {
        let seed = time_seed(ctx);
        let strips = 3 + (rnd(seed) * 5.0) as u64;
        for k in 0..strips {
            let yy = rect.top() + rnd(seed * 13 + k) * rect.height();
            let hh = 2.0 + rnd(seed * 17 + k) * 16.0;
            let dx = (rnd(seed * 19 + k) - 0.5) * 60.0 * g;
            let col = if k % 2 == 0 { with_a(t.primary, (60.0 * g) as u8) } else { with_a(t.accent2, (70.0 * g) as u8) };
            let r = Rect::from_min_max(Pos2::new(rect.left() + dx, yy), Pos2::new(rect.right() + dx, yy + hh));
            p.rect_filled(r, CornerRadius::ZERO, col);
        }
        // bloco "corrompido"
        let bx = rect.left() + rnd(seed * 23) * rect.width();
        let by = rect.top() + rnd(seed * 29) * rect.height();
        p.rect_filled(Rect::from_min_size(Pos2::new(bx, by), Vec2::new(40.0 + 120.0 * g, 6.0)), CornerRadius::ZERO, with_a(t.warning, (90.0 * g) as u8));
    }
}

/// Texto com aberração cromática e, durante uma rajada, fatias deslocadas.
pub fn glitch_text(ui: &mut Ui, t: &Theme, text: &str, size: f32, color: Color32) -> Response {
    let font = FontId::new(size, if t.cyber_mode() { FontFamily::Monospace } else { FontFamily::Proportional });
    let main = ui.painter().layout_no_wrap(text.to_string(), font.clone(), color);
    let (rect, resp) = ui.allocate_exact_size(main.size(), Sense::hover());
    let p = ui.painter();
    if t.cyber_mode() {
        let g = glitch_level(ui.ctx(), t);
        let seed = time_seed(ui.ctx());
        let off = 1.4 + g * 7.0 * (rnd(seed) - 0.3);
        let mag = ui.painter().layout_no_wrap(text.to_string(), font.clone(), with_a(t.accent2, 200));
        let cy = ui.painter().layout_no_wrap(text.to_string(), font.clone(), with_a(t.primary, 200));
        p.galley(rect.min + Vec2::new(-off, 0.0), mag, color);
        p.galley(rect.min + Vec2::new(off, 0.5), cy, color);
        p.galley(rect.min, main.clone(), color);
        if g > 0.0 {
            for k in 0..3u64 {
                let y0 = rect.top() + rnd(seed * 7 + k) * rect.height();
                let h = 2.0 + rnd(seed * 11 + k) * rect.height() * 0.35;
                let dx = (rnd(seed * 3 + k) - 0.5) * 24.0 * g;
                let clip = Rect::from_min_max(Pos2::new(rect.left() - 30.0, y0), Pos2::new(rect.right() + 30.0, y0 + h));
                let pc = p.with_clip_rect(clip);
                pc.rect_filled(clip.intersect(rect.expand2(Vec2::new(30.0, 0.0))), CornerRadius::ZERO, t.bg);
                pc.galley(rect.min + Vec2::new(dx, 0.0), main.clone(), color);
            }
        }
    } else {
        p.galley(rect.min, main, color);
    }
    resp
}

/// Brilho neon em volta de um retângulo.
pub fn glow_rect(p: &egui::Painter, rect: Rect, color: Color32, strength: f32) {
    for i in 1..=4 {
        let a = (strength * 40.0 / i as f32) as u8;
        p.rect_stroke(rect.expand(i as f32 * 1.6), CornerRadius::same(2 + i as u8), Stroke::new(1.6f32, color.gamma_multiply(a as f32 / 255.0)), egui::StrokeKind::Outside);
    }
}

fn flicker(ctx: &egui::Context, t: &Theme, salt: u64) -> f32 {
    if !t.fx {
        return 1.0;
    }
    let s = time_seed(ctx) / 2;
    if rnd(s * 101 + salt) > 0.97 {
        0.35
    } else {
        1.0
    }
}

// ------------------------------------------------------------------ componentes

pub fn card<R>(ui: &mut Ui, t: &Theme, add: impl FnOnce(&mut Ui) -> R) -> R {
    if t.cyber_mode() {
        let slot = ui.painter().add(Shape::Noop);
        let inner = egui::Frame::default().inner_margin(Margin::same(18)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Dentro de ui.columns o layout vem "justificado": texto espaçado e botões esticados.
            // set_max_width faz os textos quebrarem linha em vez de estourar o cartão.
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_max_width(ui.available_width());
                add(ui)
            })
            .inner
        });
        let rect = inner.response.rect;
        let fl = flicker(ui.ctx(), t, rect.top() as u64);
        let c = 14.0;
        let pts = vec![
            Pos2::new(rect.left() + c, rect.top()),
            Pos2::new(rect.right(), rect.top()),
            Pos2::new(rect.right(), rect.bottom() - c),
            Pos2::new(rect.right() - c, rect.bottom()),
            Pos2::new(rect.left(), rect.bottom()),
            Pos2::new(rect.left(), rect.top() + c),
        ];
        let shapes = vec![Shape::convex_polygon(pts, t.surface, Stroke::new(1.0f32, t.border))];
        ui.painter().set(slot, Shape::Vec(shapes));
        // detalhes neon por cima (só nas bordas, não cobrem o conteúdo)
        let p = ui.painter();
        let accent = t.primary;
        let a = accent.gamma_multiply(fl);
        let s = Stroke::new(2.0f32, a);
        let l = 18.0;
        let c = 14.0;
        p.line_segment([Pos2::new(rect.right() - l, rect.top()), Pos2::new(rect.right(), rect.top())], s);
        p.line_segment([Pos2::new(rect.right(), rect.top()), Pos2::new(rect.right(), rect.top() + l)], s);
        p.line_segment([Pos2::new(rect.left(), rect.bottom() - l), Pos2::new(rect.left(), rect.bottom())], s);
        p.line_segment([Pos2::new(rect.left(), rect.bottom()), Pos2::new(rect.left() + l, rect.bottom())], s);
        p.line_segment([Pos2::new(rect.left(), rect.top() + c), Pos2::new(rect.left() + c, rect.top())], Stroke::new(1.5f32, t.accent2.gamma_multiply(0.85 * fl)));
        p.line_segment([Pos2::new(rect.right() - c, rect.bottom()), Pos2::new(rect.right(), rect.bottom() - c)], Stroke::new(1.5f32, t.accent2.gamma_multiply(0.85 * fl)));
        for i in 0..3 {
            let x = rect.left() + c + 10.0 + i as f32 * 7.0;
            p.line_segment([Pos2::new(x, rect.top() + 4.0), Pos2::new(x + 4.0, rect.top() + 4.0)], Stroke::new(1.0f32, a.gamma_multiply(0.7)));
        }
        return inner.inner;
    }
    egui::Frame::default()
        .fill(t.surface)
        .stroke(Stroke::new(1.0f32, t.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), add).inner
        })
        .inner
}

/// Caminho no estilo de terminal mostrado acima do título no modo Cyber.
pub fn page_header(ui: &mut Ui, t: &Theme, title: &str, subtitle: &str) {
    ui.add_space(4.0);
    if t.cyber_mode() {
        let path: String = title
            .to_uppercase()
            .chars()
            .map(|c| match c {
                'Á' | 'Ã' | 'Â' => 'A',
                'Ç' => 'C',
                'É' | 'Ê' => 'E',
                'Í' => 'I',
                'Ó' | 'Õ' | 'Ô' => 'O',
                'Ú' => 'U',
                ' ' => '_',
                c => c,
            })
            .collect();
        let blink = if (ui.ctx().input(|i| i.time) * 2.0) as i64 % 2 == 0 { "█" } else { " " };
        ui.label(RichText::new(format!("> SYS://PULSOPC/{}{}", path, blink)).family(FontFamily::Monospace).size(11.5).color(t.accent2));
        glitch_text(ui, t, &title.to_uppercase(), 28.0, t.text);
    } else {
        ui.label(RichText::new(title).size(26.0).strong().color(t.text));
    }
    ui.label(RichText::new(subtitle).size(14.0).color(t.text2));
    ui.add_space(12.0);
}

pub fn section_title(ui: &mut Ui, t: &Theme, title: &str) {
    if t.cyber_mode() {
        // horizontal_wrapped: títulos longos quebram linha em vez de estourar o cartão.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("//").family(FontFamily::Monospace).size(14.0).color(t.accent2));
            ui.label(RichText::new(title.to_uppercase()).family(FontFamily::Monospace).size(14.5).strong().color(t.primary));
        });
    } else {
        ui.label(RichText::new(title).size(16.0).strong().color(t.text));
    }
}

pub fn chip(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    let cyber = ui.visuals().window_corner_radius == CornerRadius::same(2);
    let mut f = egui::Frame::default().fill(bg).corner_radius(if cyber { CornerRadius::same(1) } else { CornerRadius::same(10) }).inner_margin(Margin::symmetric(8, 2));
    if cyber {
        f = f.stroke(Stroke::new(1.0f32, fg.gamma_multiply(0.55)));
    }
    f.show(ui, |ui| {
        let rt = RichText::new(if cyber { text.to_uppercase() } else { text.to_string() }).size(if cyber { 10.5 } else { 11.5 }).color(fg);
        // Etiqueta curta: não quebra palavra no meio ("APLICADO" saía como "APLI / CADO").
        ui.add(egui::Label::new(if cyber { rt.family(FontFamily::Monospace) } else { rt }).extend());
    });
}

pub fn primary_button(ui: &mut Ui, t: &Theme, text: &str, enabled: bool) -> Response {
    if t.cyber_mode() {
        let b = egui::Button::new(RichText::new(text.to_uppercase()).family(FontFamily::Monospace).color(if enabled { t.on_primary } else { t.text3 }).strong())
            .fill(if enabled { t.primary } else { t.surface_active })
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(1))
            .min_size(Vec2::new(0.0, 34.0));
        let r = ui.add_enabled(enabled, b);
        if enabled {
            glow_rect(ui.painter(), r.rect, t.primary, if r.hovered() { 1.6 } else { 0.9 });
        }
        return r;
    }
    let b = egui::Button::new(RichText::new(text).color(if enabled { t.on_primary } else { t.text3 }).strong())
        .fill(if enabled { t.primary } else { t.surface_active })
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(10))
        .min_size(Vec2::new(0.0, 34.0));
    ui.add_enabled(enabled, b)
}

pub fn ghost_button(ui: &mut Ui, t: &Theme, text: &str, enabled: bool) -> Response {
    if t.cyber_mode() {
        let b = egui::Button::new(RichText::new(text.to_uppercase()).family(FontFamily::Monospace).color(if enabled { t.primary } else { t.text3 }))
            .fill(t.primary_subtle)
            .stroke(Stroke::new(1.0f32, t.primary.gamma_multiply(0.7)))
            .corner_radius(CornerRadius::same(1))
            .min_size(Vec2::new(0.0, 32.0));
        let r = ui.add_enabled(enabled, b);
        if r.hovered() && enabled {
            glow_rect(ui.painter(), r.rect, t.primary, 0.8);
        }
        return r;
    }
    let b = egui::Button::new(RichText::new(text).color(t.text))
        .fill(t.surface_hover)
        .stroke(Stroke::new(1.0f32, t.border))
        .corner_radius(CornerRadius::same(10))
        .min_size(Vec2::new(0.0, 32.0));
    ui.add_enabled(enabled, b)
}

/// Ação de linha de lista (Otimizar, Desfazer, Encerrar): discreta, para não competir com o
/// botão principal da página. Ganha fundo só ao passar o mouse.
pub fn row_button(ui: &mut Ui, t: &Theme, text: &str, color: Color32, enabled: bool) -> Response {
    let label = if t.cyber_mode() { RichText::new(text.to_uppercase()).family(FontFamily::Monospace) } else { RichText::new(text) };
    let b = egui::Button::new(label.color(if enabled { color } else { t.text3 }))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0f32, if enabled { color.gamma_multiply(0.45) } else { t.border }))
        .corner_radius(t.r(8))
        .min_size(Vec2::new(0.0, 28.0));
    ui.add_enabled(enabled, b)
}

pub fn danger_button(ui: &mut Ui, t: &Theme, text: &str, enabled: bool) -> Response {
    let cyber = t.cyber_mode();
    let label = if cyber { RichText::new(text.to_uppercase()).family(FontFamily::Monospace) } else { RichText::new(text) };
    let b = egui::Button::new(label.color(t.danger))
        .fill(t.danger_subtle)
        .stroke(Stroke::new(1.0f32, t.danger.gamma_multiply(0.6)))
        .corner_radius(t.r(10))
        .min_size(Vec2::new(0.0, 30.0));
    let r = ui.add_enabled(enabled, b);
    if cyber && r.hovered() && enabled {
        glow_rect(ui.painter(), r.rect, t.danger, 0.8);
    }
    r
}

/// Interruptor liga/desliga. `label` é o nome lido pelo leitor de tela.
pub fn toggle(ui: &mut Ui, t: &Theme, label: &str, on: bool, busy: bool) -> Response {
    let size = Vec2::new(40.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(size, if busy { Sense::hover() } else { Sense::click() });
    let anim = ui.ctx().animate_bool_responsive(resp.id, on);
    let p = ui.painter();
    if t.cyber_mode() {
        let col = if busy { t.text3 } else if on { t.primary } else { t.text3 };
        p.rect_filled(rect, CornerRadius::same(1), if on && !busy { t.primary_subtle } else { t.input });
        p.rect_stroke(rect, CornerRadius::same(1), Stroke::new(1.0f32, col.gamma_multiply(0.9)), egui::StrokeKind::Inside);
        let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, anim);
        let knob = Rect::from_center_size(Pos2::new(x, rect.center().y), Vec2::new(14.0, 14.0));
        p.rect_filled(knob, CornerRadius::same(1), col);
        if on && !busy {
            glow_rect(p, rect, t.primary, 0.7);
        }
    } else {
        let bg = if busy {
            t.surface_active
        } else if on {
            t.primary
        } else {
            t.surface_active
        };
        p.rect_filled(rect, CornerRadius::same(11), bg);
        if !on {
            // contorno com 3:1 ou mais: desligado continua visível no tema Claro
            p.rect_stroke(rect, CornerRadius::same(11), Stroke::new(1.0f32, t.text3), egui::StrokeKind::Inside);
        }
        let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, anim);
        let knob = if busy || !on { t.text3 } else { t.on_primary };
        p.circle_filled(Pos2::new(x, rect.center().y), if on { 8.0 } else { 7.0 }, knob);
    }
    focus_ring(ui, t, &resp, CornerRadius::same(if t.cyber_mode() { 2 } else { 13 }));
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, !busy, on, label));
    if busy {
        ui.ctx().request_repaint();
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn progress(ui: &mut Ui, t: &Theme, frac: f32, color: Color32, height: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let frac = frac.clamp(0.0, 1.0);
    if t.cyber_mode() {
        // barra em blocos
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::ZERO, t.input);
        let block = 7.0;
        let gap = 2.0;
        let n = ((rect.width() + gap) / (block + gap)).floor() as i32;
        let lit = (n as f32 * frac).round() as i32;
        for i in 0..n {
            let x = rect.left() + i as f32 * (block + gap);
            let r = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(block, rect.height()));
            p.rect_filled(r, CornerRadius::ZERO, if i < lit { color } else { color.gamma_multiply(0.12) });
        }
        if lit > 0 {
            let mut f = rect;
            f.set_width(lit as f32 * (block + gap) - gap);
            glow_rect(p, f, color, 0.5);
        }
        return;
    }
    let r = (height / 2.0) as u8;
    ui.painter().rect_filled(rect, CornerRadius::same(r), t.surface_active);
    let mut f = rect;
    f.set_width(rect.width() * frac);
    if f.width() > 0.5 {
        ui.painter().rect_filled(f, CornerRadius::same(r), color);
    }
}

/// Anel de pontuação (segmentado e com brilho no modo Cyber).
pub fn score_ring(ui: &mut Ui, t: &Theme, score: Option<u32>, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let r = size / 2.0 - 12.0;
    let start = -std::f32::consts::FRAC_PI_2;
    if t.cyber_mode() {
        let time = ui.ctx().input(|i| i.time) as f32;
        // anel externo tracejado girando
        let spin = if t.fx { time * 0.4 } else { 0.0 };
        for i in 0..36 {
            if i % 3 == 0 {
                continue;
            }
            let a0 = spin + i as f32 * std::f32::consts::TAU / 36.0;
            let a1 = a0 + std::f32::consts::TAU / 36.0 * 0.6;
            p.line_segment([c + Vec2::angled(a0) * (r + 9.0), c + Vec2::angled(a1) * (r + 9.0)], Stroke::new(1.2f32, t.accent2.gamma_multiply(0.7)));
        }
        let segs = 50;
        let lit = score.map(|s| (s as f32 / 100.0 * segs as f32).round() as i32).unwrap_or(0);
        let col = score.map(|s| t.band_color(s)).unwrap_or(t.text3);
        for i in 0..segs {
            let a0 = start + i as f32 * std::f32::consts::TAU / segs as f32;
            let a1 = a0 + std::f32::consts::TAU / segs as f32 * 0.7;
            let on = i < lit;
            let pts: Vec<Pos2> = (0..=4).map(|k| c + Vec2::angled(a0 + (a1 - a0) * k as f32 / 4.0) * r).collect();
            if on {
                p.add(Shape::line(pts.clone(), Stroke::new(16.0f32, col.gamma_multiply(0.12))));
            }
            p.add(Shape::line(pts, Stroke::new(10.0f32, if on { col } else { t.surface_active })));
        }
        p.circle_stroke(c, r - 12.0, Stroke::new(1.0f32, t.border));
        match score {
            Some(s) => {
                let txt = format!("{:02}", s);
                let font = FontId::monospace(size * 0.27);
                let g = glitch_level(ui.ctx(), t);
                let off = 1.5 + g * 5.0;
                p.text(c - Vec2::new(off, 8.0), egui::Align2::CENTER_CENTER, &txt, font.clone(), with_a(t.accent2, 190));
                p.text(c + Vec2::new(off, -8.0), egui::Align2::CENTER_CENTER, &txt, font.clone(), with_a(t.primary, 190));
                p.text(c - Vec2::new(0.0, 8.0), egui::Align2::CENTER_CENTER, &txt, font, t.text);
                p.text(c + Vec2::new(0.0, size * 0.17), egui::Align2::CENTER_CENTER, "/ 100", FontId::monospace(12.0), t.text3);
            }
            None => {
                let dots = ".".repeat(((time * 3.0) as usize % 3) + 1);
                p.text(c, egui::Align2::CENTER_CENTER, format!("SCAN{}", dots), FontId::monospace(14.0), t.primary);
            }
        }
        return;
    }
    p.circle_stroke(c, r, Stroke::new(12.0f32, t.surface_active));
    if let Some(s) = score {
        let col = t.band_color(s);
        let frac = s as f32 / 100.0;
        let n = 90;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = start + std::f32::consts::TAU * frac * i as f32 / n as f32;
                c + Vec2::new(a.cos(), a.sin()) * r
            })
            .collect();
        p.add(Shape::line(pts, Stroke::new(12.0f32, col)));
        p.text(c - Vec2::new(0.0, 8.0), egui::Align2::CENTER_CENTER, s.to_string(), FontId::proportional(size * 0.28), t.text);
        p.text(c + Vec2::new(0.0, size * 0.17), egui::Align2::CENTER_CENTER, "de 100", FontId::proportional(13.0), t.text3);
    } else {
        p.text(c, egui::Align2::CENTER_CENTER, "…", FontId::proportional(size * 0.25), t.text3);
    }
}

pub fn sparkline(ui: &mut Ui, t: &Theme, data: &[f32], max: f32, color: Color32, height: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let p = ui.painter();
    p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0f32, t.border));
    if data.len() < 4 {
        return;
    }
    let n = 60usize;
    let step = rect.width() / (n - 1) as f32;
    let start = n.saturating_sub(data.len());
    let pts: Vec<Pos2> = data
        .iter()
        .rev()
        .take(n)
        .rev()
        .enumerate()
        .map(|(i, v)| {
            let x = rect.left() + (start + i) as f32 * step;
            let y = rect.bottom() - (v / max).clamp(0.0, 1.0) * (rect.height() - 2.0);
            Pos2::new(x, y)
        })
        .collect();
    for w in pts.windows(2) {
        let quad = vec![w[0], w[1], Pos2::new(w[1].x, rect.bottom()), Pos2::new(w[0].x, rect.bottom())];
        p.add(Shape::convex_polygon(quad, color.gamma_multiply(if t.cyber_mode() { 0.10 } else { 0.15 }), Stroke::NONE));
    }
    if t.cyber_mode() {
        p.add(Shape::line(pts.clone(), Stroke::new(6.0f32, color.gamma_multiply(0.12))));
        p.add(Shape::line(pts.clone(), Stroke::new(3.0f32, color.gamma_multiply(0.3))));
        p.add(Shape::line(pts.clone(), Stroke::new(1.5f32, color)));
        if let Some(last) = pts.last() {
            p.circle_filled(*last, 3.0, color);
        }
    } else {
        p.add(Shape::line(pts, Stroke::new(2.0f32, color)));
    }
}

/// Gráfico radar com rótulos e valores de 0 a 1.
pub fn radar(ui: &mut Ui, t: &Theme, items: &[(&str, f32)], size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), size), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let r = size / 2.0 - 34.0;
    let n = items.len().max(3);
    let ang = |i: usize| -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
    let grid = if t.cyber_mode() { t.accent2.gamma_multiply(0.25) } else { t.border };
    for ring in 1..=4 {
        let rr = r * ring as f32 / 4.0;
        let pts: Vec<Pos2> = (0..=n).map(|i| c + Vec2::angled(ang(i % n)) * rr).collect();
        p.add(Shape::line(pts, Stroke::new(1.0f32, grid)));
    }
    for i in 0..n {
        p.line_segment([c, c + Vec2::angled(ang(i)) * r], Stroke::new(1.0f32, grid));
    }
    let pts: Vec<Pos2> = items.iter().enumerate().map(|(i, (_, v))| c + Vec2::angled(ang(i)) * r * v.clamp(0.05, 1.0)).collect();
    for i in 0..pts.len() {
        let tri = vec![c, pts[i], pts[(i + 1) % pts.len()]];
        p.add(Shape::convex_polygon(tri, t.primary.gamma_multiply(0.18), Stroke::NONE));
    }
    let mut closed = pts.clone();
    closed.push(pts[0]);
    if t.cyber_mode() {
        p.add(Shape::line(closed.clone(), Stroke::new(6.0f32, t.primary.gamma_multiply(0.15))));
    }
    p.add(Shape::line(closed, Stroke::new(2.0f32, t.primary)));
    for pt in &pts {
        if t.cyber_mode() {
            p.rect_filled(Rect::from_center_size(*pt, Vec2::splat(5.0)), CornerRadius::ZERO, t.primary);
        } else {
            p.circle_filled(*pt, 3.0, t.primary);
        }
    }
    let font = if t.cyber_mode() { FontId::monospace(11.0) } else { FontId::proportional(12.0) };
    for (i, (label, _)) in items.iter().enumerate() {
        let pos = c + Vec2::angled(ang(i)) * (r + 18.0);
        let l = if t.cyber_mode() { label.to_uppercase() } else { label.to_string() };
        p.text(pos, egui::Align2::CENTER_CENTER, l, font.clone(), t.text2);
    }
}

pub fn stat_tile(ui: &mut Ui, t: &Theme, label: &str, value: &str, color: Color32) {
    let resp = egui::Frame::default()
        .fill(t.surface_hover)
        .corner_radius(t.r(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(value).size(20.0).strong().family(t.num_family()).color(color));
                let l = if t.cyber_mode() { label.to_uppercase() } else { label.to_string() };
                ui.label(RichText::new(l).size(if t.cyber_mode() { 10.5 } else { 12.0 }).family(t.num_family()).color(t.text3));
            });
        })
        .response;
    if t.cyber_mode() {
        let r = resp.rect;
        ui.painter().line_segment([r.left_top(), r.left_bottom()], Stroke::new(2.0f32, color));
    }
}

pub fn rect_bar(ui: &mut Ui, rect: Rect, t: &Theme, frac: f32, color: Color32) {
    let rr = if t.cyber_mode() { CornerRadius::ZERO } else { CornerRadius::same(3) };
    ui.painter().rect_filled(rect, rr, t.surface_active);
    let mut f = rect;
    f.set_width(rect.width() * frac.clamp(0.0, 1.0));
    ui.painter().rect_filled(f, rr, color);
}

#[cfg(test)]
mod contrast_tests {
    use super::*;

    /// Cor translúcida pintada sobre um fundo opaco.
    fn over(c: Color32, bg: Color32) -> Color32 {
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        let k = a as f32 / 255.0;
        let m = |x: u8, y: u8| (x as f32 * k + y as f32 * (1.0 - k)) as u8;
        Color32::from_rgb(m(r, bg.r()), m(g, bg.g()), m(b, bg.b()))
    }

    /// Texto do app precisa de 4,5:1 (WCAG 2.2, 1.4.3) nos três temas.
    #[test]
    fn theme_text_meets_wcag_aa() {
        for t in [Theme::dark(), Theme::light(), Theme::cyber()] {
            let surface = over(t.surface, t.bg);
            let pairs = [
                ("text2/surface", t.text2, surface),
                ("text3/surface", t.text3, surface),
                ("primary/surface", t.primary, surface),
                ("success/surface", t.success, surface),
                ("warning/surface", t.warning, surface),
                ("danger/surface", t.danger, surface),
                ("on_primary/primary", t.on_primary, t.primary),
                ("warning/warning_subtle", t.warning, over(t.warning_subtle, surface)),
                ("success/success_subtle", t.success, over(t.success_subtle, surface)),
                ("danger/danger_subtle", t.danger, over(t.danger_subtle, surface)),
            ];
            for (name, fg, bg) in pairs {
                let c = contrast(fg, bg);
                assert!(c >= 4.5, "{:?} {name}: {c:.2}", t.style);
            }
        }
    }
}
