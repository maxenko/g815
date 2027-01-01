//! Where each light sits on the (ANSI) keyboard, in key widths.

pub struct Key {
    pub name: &'static str,
    pub label: &'static str,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Each row: top, then `name=label:width`, or `+gap`. A width of 1 is left out.
const ROWS: &[(f64, &str)] = &[
    (
        0.0,
        "logo=G:1 +5.25 brightness=☀︎ +8.75 previous=⏮ play=⏯ next=⏭ mute=Mute",
    ),
    (
        1.25,
        "g1=G1 +0.5 esc=Esc +1 f1=F1 f2=F2 f3=F3 f4=F4 +0.5 f5=F5 f6=F6 f7=F7 f8=F8 +0.5 f9=F9 f10=F10 f11=F11 f12=F12 +0.25 printscreen=PrtSc scrolllock=ScrLk pause=Pause",
    ),
    (
        2.5,
        "g2=G2 +0.5 grave=` 1=1 2=2 3=3 4=4 5=5 6=6 7=7 8=8 9=9 0=0 minus=- equals== backspace=Backspace:2 +0.25 insert=Ins home=Home pageup=PgUp +0.25 numlock=Num num_slash=/ num_star=* num_minus=-",
    ),
    (
        3.5,
        "g3=G3 +0.5 tab=Tab:1.5 q=Q w=W e=E r=R t=T y=Y u=U i=I o=O p=P lbracket=[ rbracket=] backslash=\\:1.5 +0.25 delete=Del end=End pagedown=PgDn +0.25 num7=7 num8=8 num9=9 num_plus=+:1",
    ),
    (
        4.5,
        "g4=G4 +0.5 capslock=Caps:1.75 a=A s=S d=D f=F g=G h=H j=J k=K l=L semicolon=; quote=' enter=Enter:2.25 +3.5 num4=4 num5=5 num6=6",
    ),
    (
        5.5,
        "g5=G5 +0.5 lshift=Shift:2.25 z=Z x=X c=C v=V b=B n=N m=M comma=, period=. slash=/ rshift=Shift:2.75 +1.25 up=↑ +1.25 num1=1 num2=2 num3=3 num_enter=⏎:1",
    ),
    (
        6.5,
        "+1.5 lctrl=Ctrl:1.25 lwin=Win:1.25 lalt=Alt:1.25 space=Space:6.25 ralt=Alt:1.25 rwin=Fn:1.25 menu=Menu:1.25 rctrl=Ctrl:1.25 +0.25 left=← down=↓ right=→ +0.25 num0=0:2 num_dot=.",
    ),
];

pub fn keys() -> Vec<Key> {
    let mut keys = Vec::new();
    for &(y, row) in ROWS {
        let mut x = 0.0;
        for item in row.split_whitespace() {
            if let Some(gap) = item.strip_prefix('+') {
                x += gap.parse::<f64>().expect("gap");
                continue;
            }
            let (name, rest) = item.split_once('=').expect("name=label");
            let (label, w) = match rest.rsplit_once(':') {
                Some((label, w)) => (label, w.parse().expect("width")),
                None => (rest, 1.0),
            };
            let h = if matches!(name, "num_plus" | "num_enter") {
                2.0
            } else {
                1.0
            };
            keys.push(Key {
                name,
                label,
                x,
                y,
                w,
                h,
            });
            x += w;
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::led;
    use std::collections::BTreeSet;

    #[test]
    fn keys_are_real_lights_that_do_not_overlap() {
        let keys = keys();
        let ids: BTreeSet<u8> = keys.iter().map(|k| led(k.name).expect(k.name)).collect();
        assert_eq!(ids.len(), keys.len());
        for (i, a) in keys.iter().enumerate() {
            for b in &keys[..i] {
                let apart = |p: f64, l: f64, q: f64, m: f64| p + l <= q + 1e-9 || q + m <= p + 1e-9;
                assert!(
                    apart(a.x, a.w, b.x, b.w) || apart(a.y, a.h, b.y, b.h),
                    "{} {}",
                    a.name,
                    b.name
                );
            }
        }
        // The blocks line up on their right edges.
        for (name, edge) in [
            ("backspace", 16.5),
            ("enter", 16.5),
            ("rctrl", 16.5),
            ("pagedown", 19.75),
            ("right", 19.75),
            ("num_minus", 24.0),
            ("num6", 23.0),
            ("num_dot", 23.0),
            ("num_enter", 24.0),
            ("mute", 20.0),
        ] {
            let k = keys.iter().find(|k| k.name == name).unwrap();
            assert_eq!(k.x + k.w, edge, "{name}");
        }
    }
}
