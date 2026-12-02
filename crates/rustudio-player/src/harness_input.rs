//! Scripted keyboard and mouse input, injected into egui's raw input the way
//! a person's arrives: the harness flags (--click, --key, ...) and the MCP
//! send_input tool, on desktop and on the web.

#[derive(Default)]
pub struct HarnessInput {
    /// `--click X,Y@S` / `--key NAME@S`: input at S seconds (X,Y in the 3D
    /// view, pixels from its top-left).
    pub actions: Vec<(f32, HarnessAction)>,
    /// The pointer's last window position seen in the input (harness clicks
    /// while the game holds the mouse press there).
    pub pointer: Option<egui::Pos2>,
    /// `--shift S:HOLD`: Shift held (egui reports it as a modifier, not a key).
    pub shift: bool,
    /// Modifiers held through a `--ldrag alt+…` / `alt+shift+…` (mouse-as-touch's
    /// pinch and two-finger pan).
    pub mods: egui::Modifiers,
}

#[derive(Debug, Clone)]
pub enum HarnessAction {
    Click(f32, f32),
    Key(egui::Key, egui::Modifiers),
    /// A key held down (true) or let go (false): `--key [MOD+]NAME@S:HOLD`.
    KeyState(egui::Key, egui::Modifiers, bool),
    /// `--paste TEXT@S`: paste text into a focused TextBox.
    Paste(String),
    /// `--wheel NOTCHES@S` over the 3D view's centre (positive = forward,
    /// zoom in), or `--wheel NOTCHES@S:X,Y` at that view position.
    Wheel(f32, Option<(f32, f32)>),
    /// `--type "TEXT"@S`: typed text (egui Text events: a focused TextBox
    /// receives the characters).
    Text(String),
    /// Shift held down or let go.
    Shift(bool),
    /// The right mouse button over the 3D view's centre, down or up.
    RightButton(bool),
    /// Raw mouse motion (pixels), as a grabbed cursor reports it.
    MouseMotion(f32, f32),
    /// The cursor at a view position (`--ldrag`), and the left button there
    /// going down / up.
    PointerAt(f32, f32),
    LeftButton(f32, f32, bool),
    /// `--luau server|client FILE@S`: run Luau on that side of Play.
    Luau(bool, String),
    /// `--action NAME@S`: a Studio menu action by id (`panel_output` closes
    /// or opens the Output panel, resizing the 3D view mid-run).
    UiAction(String),
    /// `--ui-click X,Y@S`: the pointer at WINDOW position X,Y (any panel,
    /// not just the 3D view), then the left button down and up on later
    /// frames, as a real click arrives (egui widgets need the hover first).
    UiPointer(f32, f32),
    UiButton(f32, f32, bool),
    /// Modifiers held from now on (`--ldrag alt+…`).
    Mods(egui::Modifiers),
}

pub fn parse_harness_key(spec: &str) -> Option<(egui::Key, egui::Modifiers)> {
    let mut mods = egui::Modifiers::NONE;
    let mut key_name = spec.trim();
    if spec.contains('+') {
        let parts: Vec<&str> = spec.split('+').map(str::trim).filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            return None;
        }
        key_name = parts[parts.len() - 1];
        for m in &parts[..parts.len() - 1] {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => {
                    mods.ctrl = true;
                    mods.command = true;
                }
                "cmd" | "command" => {
                    mods.command = true;
                    mods.mac_cmd = true;
                }
                "shift" => mods.shift = true,
                "alt" | "opt" | "option" => mods.alt = true,
                _ => return None,
            }
        }
    }
    let key = match key_name.to_ascii_lowercase().as_str() {
        "left" => egui::Key::ArrowLeft,
        "right" => egui::Key::ArrowRight,
        "up" => egui::Key::ArrowUp,
        "down" => egui::Key::ArrowDown,
        "return" | "enter" => egui::Key::Enter,
        "backspace" | "bs" => egui::Key::Backspace,
        "delete" | "del" => egui::Key::Delete,
        "esc" | "escape" => egui::Key::Escape,
        "home" => egui::Key::Home,
        "end" => egui::Key::End,
        "tab" => egui::Key::Tab,
        "space" => egui::Key::Space,
        "slash" | "/" => egui::Key::Slash,
        _ => egui::Key::from_name(key_name)?,
    };
    Some((key, mods))
}

impl HarnessAction {
    /// "X,Y@S" for clicks, "[MOD+]NAME@S" for a key tap, "[MOD+]NAME@S:HOLD" to hold
    /// it HOLD seconds.
    pub fn parse(s: &str, click: bool) -> Option<Vec<(f32, HarnessAction)>> {
        let (what, at) = s.split_once('@')?;
        if click {
            let at: f32 = at.trim().parse().ok()?;
            let (x, y) = what.split_once(',')?;
            return Some(vec![(
                at,
                HarnessAction::Click(x.trim().parse().ok()?, y.trim().parse().ok()?),
            )]);
        }
        let (key, mods) = parse_harness_key(what)?;
        match at.split_once(':') {
            Some((at, hold)) => {
                let (at, hold): (f32, f32) = (at.trim().parse().ok()?, hold.trim().parse().ok()?);
                Some(vec![
                    (at, HarnessAction::KeyState(key, mods, true)),
                    (at + hold, HarnessAction::KeyState(key, mods, false)),
                ])
            }
            None => Some(vec![(at.trim().parse().ok()?, HarnessAction::Key(key, mods))]),
        }
    }

    /// `--dblclick X,Y@S`: two clicks 50ms apart in the 3D view.
    pub fn parse_dblclick(s: &str) -> Option<Vec<(f32, HarnessAction)>> {
        let (what, at) = s.split_once('@')?;
        let at: f32 = at.trim().parse().ok()?;
        let (x, y) = what.split_once(',')?;
        let (x, y): (f32, f32) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
        Some(vec![
            (at, HarnessAction::Click(x, y)),
            (at + 0.05, HarnessAction::Click(x, y)),
        ])
    }

    /// `--paste TEXT@S`: paste text at S seconds.
    pub fn parse_paste(s: &str) -> Option<(f32, HarnessAction)> {
        let (text, at) = s.rsplit_once('@')?;
        Some((at.trim().parse().ok()?, HarnessAction::Paste(text.to_string())))
    }

    /// `--ui-click X,Y@S` (window coordinates): move there at S, press at
    /// S + 0.05, let go at S + 0.1.
    pub fn parse_ui_click(s: &str) -> Option<Vec<(f32, HarnessAction)>> {
        let (xy, at) = s.split_once('@')?;
        let at: f32 = at.trim().parse().ok()?;
        let (x, y) = xy.split_once(',')?;
        let (x, y): (f32, f32) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
        Some(vec![
            (at, HarnessAction::UiPointer(x, y)),
            (at + 0.05, HarnessAction::UiButton(x, y, true)),
            (at + 0.1, HarnessAction::UiButton(x, y, false)),
        ])
    }

    /// `--wheel NOTCHES@S` or `--wheel NOTCHES@S:X,Y` (view coordinates).
    pub fn parse_wheel(s: &str) -> Option<(f32, HarnessAction)> {
        let (n, at) = s.split_once('@')?;
        let n: f32 = n.trim().parse().ok()?;
        let (at, pos) = match at.split_once(':') {
            Some((at, xy)) => {
                let (x, y) = xy.split_once(',')?;
                (at, Some((x.trim().parse().ok()?, y.trim().parse().ok()?)))
            }
            None => (at, None),
        };
        Some((at.trim().parse().ok()?, HarnessAction::Wheel(n, pos)))
    }

    /// `--type TEXT@S` (the last '@' splits, so the text may hold one).
    pub fn parse_type(s: &str) -> Option<(f32, HarnessAction)> {
        let (text, at) = s.rsplit_once('@')?;
        Some((at.trim().parse().ok()?, HarnessAction::Text(text.to_string())))
    }

    /// `--ldrag X1,Y1>X2,Y2@S`: left-drag in the 3D view (view coordinates):
    /// press at S, move in 10 steps over 0.5 s, let go at S + 0.6.
    /// `--lhold X,Y@S:HOLD`: the left button pressed at X,Y at S, let go at S + HOLD
    /// (a game's press-and-hold, e.g. carrying a grabbed part).
    pub fn parse_lhold(s: &str) -> Option<Vec<(f32, HarnessAction)>> {
        let (xy, when) = s.split_once('@')?;
        let (at, hold) = when.split_once(':')?;
        let (at, hold): (f32, f32) = (at.trim().parse().ok()?, hold.trim().parse().ok()?);
        let (x, y) = xy.split_once(',')?;
        let (x, y): (f32, f32) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
        Some(vec![
            (at - 0.2, HarnessAction::PointerAt(x, y)),
            (at, HarnessAction::LeftButton(x, y, true)),
            (at + hold, HarnessAction::LeftButton(x, y, false)),
        ])
    }

    pub fn parse_ldrag(s: &str) -> Option<Vec<(f32, HarnessAction)>> {
        // (alt+ / alt+shift+: the modifiers held through the drag)
        let (mods, s) = if let Some(rest) = s.strip_prefix("alt+shift+") {
            (egui::Modifiers { alt: true, shift: true, ..Default::default() }, rest)
        } else if let Some(rest) = s.strip_prefix("alt+") {
            (egui::Modifiers { alt: true, ..Default::default() }, rest)
        } else {
            (egui::Modifiers::NONE, s)
        };
        let (what, at) = s.split_once('@')?;
        let at: f32 = at.trim().parse().ok()?;
        let (a, b) = what.split_once('>')?;
        let xy = |p: &str| -> Option<(f32, f32)> {
            let (x, y) = p.split_once(',')?;
            Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
        };
        let ((x1, y1), (x2, y2)) = (xy(a)?, xy(b)?);
        let mut v = vec![(at - 0.2, HarnessAction::PointerAt(x1, y1)), (at, HarnessAction::LeftButton(x1, y1, true))];
        for k in 1..=10 {
            let f = k as f32 / 10.0;
            v.push((at + 0.05 * k as f32, HarnessAction::PointerAt(x1 + (x2 - x1) * f, y1 + (y2 - y1) * f)));
        }
        v.push((at + 0.6, HarnessAction::LeftButton(x2, y2, false)));
        if mods != egui::Modifiers::NONE {
            v.insert(0, (at - 0.25, HarnessAction::Mods(mods)));
            v.push((at + 0.7, HarnessAction::Mods(egui::Modifiers::NONE)));
        }
        Some(v)
    }

    /// `--rhold S:HOLD`: the right button held from S for HOLD seconds, the
    /// mouse still (a game's hold-to-aim).
    pub fn parse_rhold(s: &str) -> Option<Vec<(f32, HarnessAction)>> {
        let (at, hold) = s.split_once(':')?;
        let (at, hold): (f32, f32) = (at.trim().parse().ok()?, hold.trim().parse().ok()?);
        Some(vec![
            (at, HarnessAction::RightButton(true)),
            (at + hold, HarnessAction::RightButton(false)),
        ])
    }

    /// `--rdrag DX,DY@S`: right-drag over the view: press at S, move DX,DY
    /// pixels in 10 steps over 0.5 s, let go at S + 0.6.
    pub fn parse_rdrag(s: &str) -> Option<Vec<(f32, HarnessAction)>> {
        let (what, at) = s.split_once('@')?;
        let at: f32 = at.trim().parse().ok()?;
        let (x, y) = what.split_once(',')?;
        let (dx, dy): (f32, f32) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
        let mut v = vec![(at, HarnessAction::RightButton(true))];
        for k in 1..=10 {
            v.push((
                at + 0.05 * k as f32,
                HarnessAction::MouseMotion(dx / 10.0, dy / 10.0),
            ));
        }
        v.push((at + 0.6, HarnessAction::RightButton(false)));
        Some(v)
    }
}

impl HarnessInput {
    /// Timed harness input, injected like real events.
    /// `view_scale`: window points per view unit (a simulated device's
    /// scale: --click X,Y are then the device screen's points).
    pub fn inject(&mut self, view: egui::Rect, view_scale: f32, locked: bool, now: Option<f32>, raw: &mut egui::RawInput, mut ui_action: impl FnMut(String, &mut egui::RawInput)) {
        let Some(t) = now else { return };
        // No 3D view yet (the start page): clicks are window coordinates.
        let vp = if view.is_finite() {
            view
        } else {
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO)
        };
        // The game holds the mouse (MouseBehavior.LockCenter): a held cursor
        // never travels, so clicks land where it is held and pointer moves
        // are dropped. Moving it would read as a huge mouse
        // delta and fling a first-person camera (only --rdrag's raw motion
        // turns it then).
        // Where the real pointer is now: a held cursor's clicks happen there.
        for e in &raw.events {
            if let egui::Event::PointerMoved(p) = e {
                self.pointer = Some(*p);
            }
        }
        let held_at = self.pointer.unwrap_or(vp.center());
        let mut i = 0;
        while i < self.actions.len() {
            if self.actions[i].0 > t {
                i += 1;
                continue;
            }
            if matches!(self.actions[i].1, HarnessAction::Luau(..)) {
                i += 1;
                continue;
            }
            let (_, a) = self.actions.remove(i);
            match a {
                HarnessAction::Luau(..) => {}
                HarnessAction::Click(x, y) => {
                    let p = if locked { held_at } else { vp.min + egui::vec2(x, y) * view_scale };
                    if !locked {
                        raw.events.push(egui::Event::PointerMoved(p));
                    }
                    for pressed in [true, false] {
                        raw.events.push(egui::Event::PointerButton {
                            pos: p,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                }
                HarnessAction::Key(key, modifiers) => {
                    for pressed in [true, false] {
                        raw.events.push(egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers,
                        });
                        // A real keyboard also sends the key's character in
                        // the same frame (winit text) when no command/ctrl/alt
                        // modifier is held; "/" opening chat must not type itself.
                        let sym = key.symbol_or_name();
                        if pressed
                            && !modifiers.command
                            && !modifiers.ctrl
                            && !modifiers.alt
                            && sym.len() == 1
                            && sym.as_bytes()[0].is_ascii_graphic()
                        {
                            let ch = if modifiers.shift {
                                sym.to_uppercase()
                            } else {
                                sym.to_lowercase()
                            };
                            raw.events.push(egui::Event::Text(ch));
                        }
                    }
                }
                HarnessAction::KeyState(key, modifiers, pressed) => {
                    raw.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    });
                }
                HarnessAction::Paste(text) => raw.events.push(egui::Event::Paste(text)),
                HarnessAction::Wheel(n, at) => {
                    let p = at.map_or(vp.center(), |(x, y)| vp.min + egui::vec2(x, y) * view_scale);
                    raw.events.push(egui::Event::PointerMoved(p));
                    raw.events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: egui::vec2(0.0, n),
                        modifiers: egui::Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                    });
                }
                HarnessAction::Text(text) => raw.events.push(egui::Event::Text(text)),
                HarnessAction::Shift(on) => self.shift = on,
                HarnessAction::Mods(m) => {
                    self.mods = m;
                    raw.events.push(egui::Event::ModifiersChanged(m));
                }
                HarnessAction::RightButton(pressed) => {
                    let p = if locked { held_at } else { vp.center() };
                    if !locked {
                        raw.events.push(egui::Event::PointerMoved(p));
                    }
                    raw.events.push(egui::Event::PointerButton {
                        pos: p,
                        button: egui::PointerButton::Secondary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                HarnessAction::PointerAt(x, y) => {
                    if !locked {
                        raw.events.push(egui::Event::PointerMoved(vp.min + egui::vec2(x, y) * view_scale));
                    }
                }
                HarnessAction::LeftButton(x, y, pressed) => {
                    let p = if locked { held_at } else { vp.min + egui::vec2(x, y) * view_scale };
                    if !locked {
                        raw.events.push(egui::Event::PointerMoved(p));
                    }
                    raw.events.push(egui::Event::PointerButton {
                        pos: p,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                HarnessAction::MouseMotion(dx, dy) => {
                    raw.events.push(egui::Event::MouseMoved(egui::vec2(dx, dy)));
                }
                HarnessAction::UiAction(name) => ui_action(name, raw),
                HarnessAction::UiPointer(x, y) => {
                    raw.events.push(egui::Event::PointerMoved(egui::pos2(x, y)));
                }
                HarnessAction::UiButton(x, y, pressed) => {
                    let p = egui::pos2(x, y);
                    raw.events.push(egui::Event::PointerMoved(p));
                    raw.events.push(egui::Event::PointerButton {
                        pos: p,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
        }
        self.update_pointer(raw);
    }

    pub fn update_pointer(&mut self, raw: &egui::RawInput) {
        for e in &raw.events {
            if let egui::Event::PointerMoved(p) = e {
                self.pointer = Some(*p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(input: &mut HarnessInput, t: f32) -> Vec<egui::Event> {
        let view = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(800.0, 600.0));
        let mut raw = egui::RawInput::default();
        input.inject(view, 1.0, false, Some(t), &mut raw, |_, _| {});
        raw.events
    }

    #[test]
    fn held_key_goes_down_then_up_on_time() {
        let mut input = HarnessInput { actions: HarnessAction::parse("W@1:2", false).unwrap(), ..Default::default() };
        assert!(run(&mut input, 0.5).is_empty());
        let down = run(&mut input, 1.0);
        assert!(matches!(down[..], [egui::Event::Key { key: egui::Key::W, pressed: true, .. }]));
        assert!(run(&mut input, 2.9).is_empty());
        let up = run(&mut input, 3.0);
        assert!(matches!(up[..], [egui::Event::Key { key: egui::Key::W, pressed: false, .. }]));
        assert!(input.actions.is_empty());
    }

    #[test]
    fn click_lands_at_the_view_position() {
        let mut input = HarnessInput { actions: vec![(0.0, HarnessAction::Click(10.0, 20.0))], ..Default::default() };
        let ev = run(&mut input, 0.0);
        let at = egui::pos2(110.0, 70.0);
        assert!(matches!(ev[0], egui::Event::PointerMoved(p) if p == at));
        assert!(matches!(ev[1], egui::Event::PointerButton { pos, pressed: true, .. } if pos == at));
        assert!(matches!(ev[2], egui::Event::PointerButton { pos, pressed: false, .. } if pos == at));
    }
}
