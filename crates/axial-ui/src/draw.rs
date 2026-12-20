use super::{App, HEIGHT, Plan, State, WIDTH};
use axial_management::Palette;
use cairo::{Context, Format, ImageSurface};
use smithay_client_toolkit::shell::WaylandSurface;
use wayland_client::protocol::wl_shm;

impl App {
    pub(super) fn draw(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let (w, h) = (self.width as i32, self.height as i32);
        let mut image = ImageSurface::create(Format::ARgb32, w, h)?;
        {
            let ctx = Context::new(&image)?;
            let colors = self.config.colors();
            rgb(&ctx, colors.background);
            ctx.select_font_face(
                &self.config.style.font,
                cairo::FontSlant::Normal,
                cairo::FontWeight::Normal,
            );
            ctx.paint()?;
            let scale = (w as f64 / WIDTH as f64).min(h as f64 / HEIGHT as f64);
            ctx.translate(
                (w as f64 - WIDTH as f64 * scale) / 2.,
                (h as f64 - HEIGHT as f64 * scale) / 2.,
            );
            ctx.scale(scale, scale);
            self.panel(&ctx, colors)?;
        }
        let (buffer, pixels) = self
            .pool
            .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)?;
        pixels.copy_from_slice(&image.data()?);
        let layer = self
            .layer
            .as_ref()
            .expect("the overlay layer must exist while drawing");
        layer.wl_surface().damage_buffer(0, 0, w, h);
        buffer.attach_to(layer.wl_surface())?;
        layer.commit();
        Ok(())
    }

    fn panel(&self, c: &Context, colors: Palette) -> Result<(), cairo::Error> {
        let line = &self.editor.line;
        let command = line.text.split_whitespace().next();
        rgb(c, colors.accent);
        text(
            c,
            32.,
            44.,
            20.,
            match command {
                Some("info") => "INFO    /    About Axial",
                Some("settings") => "SETTINGS    /    Appearance and animation",
                Some("reload") => "RELOAD    /    Reload Axial configuration",
                Some("move") => "MOVE    /    Go to window",
                Some("call") => "CALL    /    Arrange in this viewport",
                Some("resize") => "RESIZE    /    Window  width  [height]",
                Some("place") => "PLACE    /    Window  x  y",
                Some("maximize") => "MAXIMIZE    /    Toggle maximization",
                Some("fullscreen") => "FULLSCREEN    /    Toggle fullscreen",
                Some("minimize") => "MINIMIZE    /    Hide window",
                Some("restore") => "RESTORE    /    Show or return to normal size",
                Some("close") => "CLOSE    /    Request window close",
                Some("disconnect") => {
                    "DISCONNECT    /    Drop all windows on this Wayland connection"
                }
                Some("kill") => "KILL    /    Terminate the client process and all its windows",
                _ => "Window command    /    Choose a command",
            },
        )?;
        rgba(c, colors.text, 0.08);
        c.rectangle(30., 66., 1060., 60.);
        c.fill()?;
        c.save()?;
        c.rectangle(46., 66., 1028., 60.);
        c.clip();
        c.set_font_size(22.);
        let advance = c.text_extents(&line.text[..line.cursor])?.x_advance();
        let x = 47. - (advance - 1020.).max(0.);
        if line.anchor != line.cursor {
            let anchor = c.text_extents(&line.text[..line.anchor])?.x_advance();
            rgb(c, colors.selection);
            c.rectangle(x + anchor.min(advance), 80., (advance - anchor).abs(), 34.);
            c.fill()?;
        }
        rgb(c, colors.text);
        text(c, x, 104., 22., &line.text)?;
        c.rectangle(x + advance, 83., 2., 27.);
        c.fill()?;
        c.restore()?;
        rgba(c, colors.text, 0.74);
        text(c, 32., 172., 15., "COMPLETIONS")?;
        text(c, 538., 172., 15., "PREVIEW")?;
        if let Some(state) = &self.state {
            let skip = self.selected.saturating_sub(5);
            for (row, item) in self.candidates.iter().skip(skip).take(6).enumerate() {
                let y = 189. + row as f64 * 59.;
                c.save()?;
                c.rectangle(30., y, 475., 56.);
                c.clip();
                if row + skip == self.selected {
                    rgb(c, colors.selection);
                    c.paint()?;
                }
                rgb(c, colors.text);
                text(c, 44., y + 23., 17., &item.label)?;
                if let Some(w) = state.windows.iter().find(|w| w.id == item.id) {
                    rgba(c, colors.text, 0.74);
                    text(c, 44., y + 44., 14., &w.title)?;
                }
                c.restore()?;
            }
            if self.config.preview
                && let Some(plan) = &self.plan
            {
                if plan.tiles.is_empty() {
                    rgb(c, colors.text);
                    text(c, 538., 238., 17., "Press Enter to run this command")?;
                } else {
                    minimap(c, state, plan, colors)?;
                }
            } else {
                rgba(c, colors.text, 0.74);
                text(
                    c,
                    538.,
                    238.,
                    17.,
                    "Search by name, app:, title:, proc:, type:, tag:, pid: or #ID",
                )?;
                if command == Some("resize") {
                    text(
                        c,
                        538.,
                        276.,
                        16.,
                        "Units:  8 (grid cells)    960px    50vw    100vh    full",
                    )?;
                    text(
                        c,
                        538.,
                        307.,
                        16.,
                        "Example:  resize Terminal#12 50vw 100vh",
                    )?;
                } else if command == Some("call") {
                    text(
                        c,
                        538.,
                        276.,
                        16.,
                        "|   columns       /   rows       +   overlay       _   space",
                    )?;
                    text(
                        c,
                        538.,
                        307.,
                        16.,
                        "Use ( ) to group and :n for a fixed number of cells.",
                    )?;
                }
            }
        }
        if let Some(error) = &self.diagnostic {
            rgb(c, colors.accent);
            text(c, 32., 590., 16., error)?;
        }
        rgba(c, colors.text, 0.74);
        text(
            c,
            32.,
            644.,
            16.,
            "↑ ↓    History          Tab / Shift+Tab    Complete          Enter    Apply          Esc    Cancel",
        )
    }
}

fn rgb(c: &Context, [r, g, b]: [f64; 3]) {
    c.set_source_rgb(r, g, b);
}

fn rgba(c: &Context, [r, g, b]: [f64; 3], alpha: f64) {
    c.set_source_rgba(r, g, b, alpha);
}

fn text(c: &Context, x: f64, y: f64, size: f64, s: &str) -> Result<(), cairo::Error> {
    c.set_font_size(size);
    c.move_to(x, y);
    c.show_text(s)
}

fn minimap(c: &Context, state: &State, plan: &Plan, colors: Palette) -> Result<(), cairo::Error> {
    let view = plan.destination().unwrap_or(plan.view);
    // Subtract in world integers first so distant windows retain cell precision.
    let mut lo = view.origin().map(i128::from);
    let view_end = view.end();
    let mut hi = view_end.map(i128::from);
    for t in &plan.tiles {
        let origin = t.rect.origin();
        let end = t.rect.end();
        for i in 0..2 {
            let p = i128::from(origin[i]);
            lo[i] = lo[i].min(p);
            hi[i] = hi[i].max(i128::from(end[i]));
        }
    }
    let span = [0, 1].map(|i| (hi[i] - lo[i]) as f64);
    let scale = (536. / span[0]).min(316. / span[1]);
    let project = |r: axial_wm::command::Rect| {
        let origin = r.origin();
        let size = r.size();
        let x = 811. + ((i128::from(origin[0]) - lo[0]) as f64 - span[0] / 2.) * scale;
        let y = 362.
            - ((i128::from(origin[1]) - lo[1]) as f64 + f64::from(size[1]) - span[1] / 2.) * scale;
        let [w, h] = size.map(|v| f64::from(v) * scale);
        (x, y, w, h)
    };
    for t in &plan.tiles {
        let (x, y, w, h) = project(t.rect);
        c.save()?;
        c.rectangle(x, y, w, h);
        if t.id.is_some() {
            rgba(c, colors.selection, 0.9)
        } else {
            rgba(c, colors.text, 0.12)
        }
        c.fill_preserve()?;
        rgb(c, colors.accent);
        c.set_line_width(1.5);
        c.stroke()?;
        c.restore()?;
    }
    // Stack labels separately so later fills never cover earlier window names.
    let mut z = 0;
    let mut rows = std::collections::HashMap::new();
    for t in &plan.tiles {
        let (x, y, w, h) = project(t.rect);
        let row = rows.entry(t.rect).or_insert(0);
        c.save()?;
        c.rectangle(x, y, w, h);
        c.clip();
        let y = y + f64::from(*row) * 48.;
        *row += 1;
        let [a, b] = [0, 1].map(|i| t.rect.size()[i] / state.grid[i]);
        if let Some(id) = t.id {
            z += 1;
            let win = state
                .window(id)
                .expect("every preview tile ID must reference a window in state");
            rgb(c, colors.text);
            text(c, x + 9., y + 24., 15., &format!("{z}  {}#{id}", win.name))?;
            if plan.destination().is_none() {
                text(c, x + 9., y + 47., 14., &format!("{a} × {b}"))?;
            }
        } else {
            text(c, x + 8., y + 22., 14., "_")?;
        }
        c.restore()?;
    }
    let (x, y, w, h) = project(view);
    rgb(c, colors.accent);
    c.set_line_width(3.);
    c.rectangle(x, y, w, h);
    c.stroke()?;
    text(
        c,
        538.,
        551.,
        15.,
        if plan.destination().is_some() {
            "Destination viewport"
        } else {
            "Viewport     /     Higher numbers are in front"
        },
    )
}
